// Loads the demo, and says what is wrong if it cannot run.
const build = document.documentElement.dataset.build;

function state() {
  return document.body.dataset.opendc;
}

function fail(why) {
  document.getElementById('failure-why').textContent = why;
  document.body.dataset.opendc = 'failed';
}

// A crash in the game reaches the page as an error from the WebAssembly.
window.addEventListener('error', (event) => {
  if (state() !== 'failed' && event.error instanceof WebAssembly.RuntimeError) {
    fail(state() === 'running' ? 'The game stopped working.' : 'The game could not start.');
  }
});

// Nothing is saved, so the browser asks before a game in progress is left.
window.addEventListener('beforeunload', (event) => {
  if (state() === 'running') {
    event.preventDefault();
    event.returnValue = '';
  }
});

// The game takes keys once its canvas has the focus.
new MutationObserver(() => {
  if (state() === 'running') {
    document.querySelector('canvas')?.focus();
  }
}).observe(document.body, { attributeFilter: ['data-opendc'] });

async function start() {
  if (!document.createElement('canvas').getContext('webgl2')) {
    fail('This browser does not offer WebGL 2, which draws the game.');
    return;
  }
  // The build is part of the address, so that a cached old file is never
  // paired with a new one.
  const game = await import(`./opendc.js?v=${build}`);
  await game.default({ module_or_path: `./opendc_bg.wasm?v=${build}` });
}

start().catch((error) => {
  console.error(error);
  fail(`The game could not be loaded: ${error.message ?? error}`);
});
