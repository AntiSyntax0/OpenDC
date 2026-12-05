# Packs the files that build.sh has laid out. Nothing is compiled here.
%global debug_package %{nil}
%global __os_install_post %{nil}

Name:       opendc
Version:    %{game_version}
Release:    1
Summary:    Open source data center building game
License:    GPL-3.0-or-later AND CC-BY-SA-4.0 AND OFL-1.1
URL:        https://github.com/AntiSyntax0/OpenDC
# Loaded while running, so that they are not found by looking at the program.
Requires:   vulkan-loader
Requires:   libstdc++
Requires:   libwayland-client
Requires:   libxkbcommon
Requires:   libxkbcommon-x11
Requires:   libX11
Requires:   libX11-xcb
Requires:   libXcursor
Requires:   libXi
Requires:   libXrandr
Requires:   libglvnd-egl
Requires:   alsa-lib

%description
Design servers part by part, build a campus, rack and cable your hardware,
sell hosting and take on client contracts.

%install
cp -a %{stage}/. %{buildroot}/

%files
/usr/bin/opendc
/usr/lib/opendc
/usr/share/applications/opendc.desktop
/usr/share/icons/hicolor/64x64/apps/opendc.png
/usr/share/icons/hicolor/256x256/apps/opendc.png
/usr/share/icons/hicolor/512x512/apps/opendc.png
/usr/share/doc/opendc
