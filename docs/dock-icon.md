# macOS: Dock icon that follows the window theme

macOS only: Linux and Windows have no dock tile plug-ins. Not built. This records how to build it, after JayJay's implementation.

## What the system does already

`script/macos-app` compiles `images/triad.icon`, which has a dark variant, into `Assets.car`. macOS picks the variant by **Settings → Appearance → Icon & widget style**, not by the window theme. With the style at Default, the icon stays light after the system turns dark. Dark → Auto makes it follow, with no code.

## How a dock tile plug-in works

An app names a plug-in in `Info.plist` under `NSDockTilePlugIn`. While the app has a Dock tile, a system process loads the plug-in and calls `setDockTile(_:)`, whether or not the app runs. The plug-in draws the tile: it observes `NSApplication.shared.effectiveAppearance`, which here is the system process's, and swaps a light image for a dark one. No timer is involved.

JayJay (`shell/mac` in its repository):

| File | Holds |
|---|---|
| `DockTilePlugin/JayJayDockTilePlugin.swift` | The principal class |
| `Sources/JayJay/App/DockIconView.swift` | Image view and appearance observation, shared by app and plug-in |
| `Sources/JayJay/App/DockIcon.swift` | The running app's side |

JayJay also offers a choice of icons: the app stores it in its defaults and posts it to the plug-in through `DistributedNotificationCenter`. triad has one icon and needs neither.

## Steps for triad

GPUI and Rust are not involved. The plug-in is Swift: in Rust it needs `unsafe`, which the workspace forbids.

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

2. `script/gen-images.swift`: write `dock-light.png` and `dock-dark.png`, 1024 px, drawn as `macIcon` with the light and dark plate and mark colours.

3. `script/macos-app`: copy the PNGs to `Contents/Resources`, and build the plug-in:

```bash
plugin=$app/Contents/PlugIns/TriadDockTile.docktileplugin
mkdir -p "$plugin/Contents/MacOS"
xcrun swiftc -O -emit-library -Xlinker -bundle -module-name TriadDockTile \
    -target "arm64-apple-macos$min_macos" packaging/macos/TriadDockTile.swift \
    -o "$plugin/Contents/MacOS/TriadDockTile"
```

4. The plug-in's `Contents/Info.plist` needs `CFBundleExecutable` = `TriadDockTile`, `CFBundleIdentifier` = `dev.triad.merge.docktile`, `CFBundlePackageType` = `BNDL` and `NSPrincipalClass` = `TriadDockTilePlugin`.

5. The app's `Info.plist` needs `NSDockTilePlugIn` = `TriadDockTile.docktileplugin`.

6. Sign the plug-in (`codesign --force --sign - "$plugin"`) before the app.

The `-target` matches the release, which is ARM64 only.

## Costs

- The plug-in overrides the icon style: a user who chooses Tinted, Clear or always-light icons gets the PNG.
- Only the Dock changes. Finder and Spotlight follow the icon style.
- A closed app has a tile only if it is kept in the Dock.
- A second language ships, and only watching the Dock proves it works.

## Checking it

The Swift above compiles to a bundle with the command in step 3. It has not run in a Dock. Build the app, keep it in the Dock, quit it, then switch between light and dark. Also check that the tile follows while triad runs without being kept in the Dock.
