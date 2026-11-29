# Music

OpenDC has 100 tracks of its own, ten of each kind: jazz, ambient, synth-funk,
Celtic and folk, classical, reggae, pop, rock, techno and synthwave. All of them
are synthesized by the game's code as they play. There are no recordings and no
samples in the game.

## The 90 original tracks

Every track outside **Classical** is made up for OpenDC from chord charts, a
groove and a seed (see `crates/opendc-audio/src/songs.rs`). They are covered by
the same license as the rest of the game.

## The ten classical tracks

These are well-known works whose composers have been dead for more than a
century, so the works themselves are out of copyright. No one's edition,
arrangement or recording is copied: the themes were written out by hand for
OpenDC, and the arrangements for its synthesizer are OpenDC's own
(`crates/opendc-audio/src/pieces.rs`). They are short excerpts and themes, not
the complete works, and may differ from the scores in places.

| In the jukebox | Composer | From |
|---|---|---|
| Ode to Joy | Ludwig van Beethoven (1770–1827) | Symphony No. 9, last movement |
| Minuet in G | Christian Petzold (1677–1733), long attributed to J. S. Bach | BWV Anh. 114 |
| Prelude in C | Johann Sebastian Bach (1685–1750) | The Well-Tempered Clavier, BWV 846, without the closing bars |
| Canon in D | Johann Pachelbel (1653–1706) | Canon and Gigue in D |
| Fur Elise | Ludwig van Beethoven | Bagatelle in A minor, WoO 59, opening section |
| Gymnopedie No. 1 | Erik Satie (1866–1925) | Trois Gymnopédies, opening theme |
| Lullaby | Johannes Brahms (1833–1897) | Wiegenlied, Op. 49 No. 4 |
| In the Hall of the Mountain King | Edvard Grieg (1843–1907) | Peer Gynt |
| Largo from the New World | Antonín Dvořák (1841–1904) | Symphony No. 9, second movement |
| Spring | Antonio Vivaldi (1678–1741) | The Four Seasons, first movement of Spring |

If a tune sounds wrong to you, please report it: the notes are plain text in
`pieces.rs` and easy to correct.
