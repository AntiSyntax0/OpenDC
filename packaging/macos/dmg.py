# The disk image for macOS, for dmgbuild. The picture behind the icons is drawn
# by tools/spritegen, and the icons go on its two light squares.
#
# dmgbuild -s packaging/macos/dmg.py -D app=<OpenDC.app> -D art=packaging/art \
#     OpenDC <result.dmg>
import os.path

app = defines["app"]  # noqa: F821
art = defines["art"]  # noqa: F821

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = os.path.join(art, "opendc.icns")
# The sharper `@2x` picture beside it is taken along.
background = os.path.join(art, "dmg-background.png")

# The height includes the title bar, which would otherwise hide the bottom of the
# picture.
window_rect = ((200, 120), (640, 476))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
arrange_by = None
icon_size = 96
text_size = 12
icon_locations = {
    os.path.basename(app): (170, 188),
    "Applications": (470, 188),
}
