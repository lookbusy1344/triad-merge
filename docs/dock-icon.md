# macOS: Dock icon that follows the window theme

This feature is for macOS only, because Linux and Windows have no dock tile plug-ins. triad does not have it yet. This file gives the steps to build it, from the implementation in JayJay.

## What the system does already

`script/macos-app` compiles `images/triad.icon`, which has a dark variant, into `Assets.car`. macOS chooses the variant from **Settings → Appearance → Icon & widget style**, not from the window theme. When the style is Default, the icon stays light after the system changes to dark. Set Dark → Auto to make the icon follow the system, with no code.

## How a dock tile plug-in works

An app names a plug-in in `Info.plist`, at `NSDockTilePlugIn`. While the app has a Dock tile, a system process loads the plug-in and calls `setDockTile(_:)`. It does this when the app runs and when it does not run. The plug-in draws the tile. It observes `NSApplication.shared.effectiveAppearance`, which here is the appearance of the system process. It replaces the light image with a dark image when the appearance changes. It uses no timer.

JayJay (`shell/mac` in its repository):

| File | Holds |
|---|---|
| `DockTilePlugin/JayJayDockTilePlugin.swift` | The principal class |
| `Sources/JayJay/App/DockIconView.swift` | Image view and appearance observation, which the app and the plug-in share |
| `Sources/JayJay/App/DockIcon.swift` | The running app's side |

JayJay also lets the user choose an icon. The app keeps the choice in its defaults and sends it to the plug-in through `DistributedNotificationCenter`. triad has one icon and does not use these parts.

## Steps for triad

These steps do not use GPUI or Rust. The plug-in is Swift, because in Rust it must use `unsafe`, which the workspace forbids.

1. `packaging/macos/TriadDockTile.swift`:

```swift
import AppKit

@objc(TriadDockTilePlugin)
final class TriadDockTilePlugin: NSObject, NSDockTilePlugIn {
    private var observation: NSKeyValueObservation?

    func setDockTile(_ dockTile: NSDockTile?) {
        observation = nil
        // <app>/Contents/PlugIns/<plugin>
        let appURL = Bundle(for: Self.self).bundleURL
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        guard let dockTile,
              let app = Bundle(url: appURL),
              let light = app.image(forResource: "dock-light"),
              let dark = app.image(forResource: "dock-dark")
        else { return }

        let view = NSImageView(frame: NSRect(origin: .zero, size: dockTile.size))
        view.imageScaling = .scaleAxesIndependently
        dockTile.contentView = view
        observation = NSApplication.shared.observe(\.effectiveAppearance, options: [.initial, .new]) { host, _ in
            DispatchQueue.main.async {
                let isDark = host.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
                view.image = isDark ? dark : light
                dockTile.display()
            }
        }
    }
}
```

2. In `script/gen-images.swift`, write `dock-light.png` and `dock-dark.png` at 1024 px. Draw them as `macIcon` with the light and the dark colours of the plate and the mark.

3. In `script/macos-app`, copy the PNGs to `Contents/Resources`. Then build the plug-in:

```bash
plugin=$app/Contents/PlugIns/TriadDockTile.docktileplugin
mkdir -p "$plugin/Contents/MacOS"
xcrun swiftc -O -emit-library -Xlinker -bundle -module-name TriadDockTile \
    -target "arm64-apple-macos$min_macos" packaging/macos/TriadDockTile.swift \
    -o "$plugin/Contents/MacOS/TriadDockTile"
```

4. In the `Contents/Info.plist` of the plug-in, set `CFBundleExecutable` = `TriadDockTile`, `CFBundleIdentifier` = `dev.triad.merge.docktile`, `CFBundlePackageType` = `BNDL` and `NSPrincipalClass` = `TriadDockTilePlugin`.

5. In the `Info.plist` of the app, set `NSDockTilePlugIn` = `TriadDockTile.docktileplugin`.

6. Sign the plug-in (`codesign --force --sign - "$plugin"`) before you sign the app.

The `-target` is the same as the release, which is for ARM64 only.

## Costs

- The plug-in overrides the icon style. A user who chooses Tinted, Clear or icons that are always light gets the PNG.
- Only the Dock changes. Finder and Spotlight follow the icon style.
- A closed app has a tile only if the user keeps it in the Dock.
- The release has a second language. Only a person who watches the Dock can prove that the plug-in operates.

## How to check it

The command in step 3 compiles the Swift above to a bundle. The bundle has not run in a Dock. To check it, do these steps:

1. Build the app.
2. Keep it in the Dock.
3. Quit it.
4. Change between light and dark.

Then make sure that the tile follows the appearance while triad runs and is not kept in the Dock.
