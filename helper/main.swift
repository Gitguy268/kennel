// Runs macOS in a machine with Apple's Virtualization framework.
//
//   kennel-macos latest                                       the newest macOS this Mac can run
//   kennel-macos test <folder>                                makes an empty machine and has Apple's framework check it
//   kennel-macos install <folder> <image> <cpus> <MB> <GB>    installs, progress on standard output
//   kennel-macos run <folder> <socket> <name> <cpus> <MB> <clipboard 0|1> [first name]
//
// `run` listens on the socket and answers the few QMP commands Kennel uses, so the app treats these
// machines like all others.
import AppKit
import Virtualization

func say(_ object: [String: Any]) {
    FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: object, options: .withoutEscapingSlashes) + Data("\n".utf8))
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func number(_ text: String) -> UInt64 { UInt64(text) ?? { fail("Not a number: \(text)") }() }

@MainActor
struct Files {
    let folder: URL
    var disk: URL { folder.appending(path: "disk.img") }
    var auxiliary: URL { folder.appending(path: "auxiliary.bin") }
    var model: URL { folder.appending(path: "model.bin") }
    var identifier: URL { folder.appending(path: "identifier.bin") }
    var started: URL { folder.appending(path: "started") }

    func configuration(cpus: UInt64, memory: UInt64, clipboard: Bool) throws -> VZVirtualMachineConfiguration {
        guard let hardware = VZMacHardwareModel(dataRepresentation: try Data(contentsOf: model)), hardware.isSupported,
              let machine = VZMacMachineIdentifier(dataRepresentation: try Data(contentsOf: identifier))
        else { fail("This Mac can't run this machine.") }
        let platform = VZMacPlatformConfiguration()
        platform.hardwareModel = hardware
        platform.machineIdentifier = machine
        platform.auxiliaryStorage = VZMacAuxiliaryStorage(url: auxiliary)

        let c = VZVirtualMachineConfiguration()
        c.platform = platform
        c.bootLoader = VZMacOSBootLoader()
        c.cpuCount = min(max(Int(cpus), VZVirtualMachineConfiguration.minimumAllowedCPUCount), VZVirtualMachineConfiguration.maximumAllowedCPUCount)
        c.memorySize = min(max(memory << 20, VZVirtualMachineConfiguration.minimumAllowedMemorySize), VZVirtualMachineConfiguration.maximumAllowedMemorySize)
        c.storageDevices = [VZVirtioBlockDeviceConfiguration(attachment: try VZDiskImageStorageDeviceAttachment(url: disk, readOnly: false))]
        let graphics = VZMacGraphicsDeviceConfiguration()
        graphics.displays = [VZMacGraphicsDisplayConfiguration(widthInPixels: 2560, heightInPixels: 1600, pixelsPerInch: 220)]
        c.graphicsDevices = [graphics]
        let network = VZVirtioNetworkDeviceConfiguration()
        network.attachment = VZNATNetworkDeviceAttachment()
        c.networkDevices = [network]
        let sound = VZVirtioSoundDeviceConfiguration()
        let speaker = VZVirtioSoundDeviceOutputStreamConfiguration()
        speaker.sink = VZHostAudioOutputStreamSink()
        sound.streams = [speaker]
        c.audioDevices = [sound]
        c.keyboards = [VZMacKeyboardConfiguration()]
        c.pointingDevices = [VZMacTrackpadConfiguration(), VZUSBScreenCoordinatePointingDeviceConfiguration()]
        c.entropyDevices = [VZVirtioEntropyDeviceConfiguration()]
        if clipboard {
            let port = VZVirtioConsolePortConfiguration()
            port.name = VZSpiceAgentPortAttachment.spiceAgentPortName
            port.attachment = VZSpiceAgentPortAttachment()
            let console = VZVirtioConsoleDeviceConfiguration()
            console.ports[0] = port
            c.consoleDevices = [console]
        }
        try c.validate()
        return c
    }
}

@MainActor
func requirements(_ image: VZMacOSRestoreImage) -> VZMacOSConfigurationRequirements {
    guard let r = image.mostFeaturefulSupportedConfiguration, r.hardwareModel.isSupported else {
        fail("This version of macOS does not run in a machine on this Mac. Update macOS on the Mac, or choose an older version.")
    }
    return r
}

/// Makes the empty disk and the identity of a new machine.
@MainActor
func prepare(_ files: Files, _ needs: VZMacOSConfigurationRequirements, gigabytes: UInt64) throws {
    // Start clean: half an installation is of no use.
    for old in [files.disk, files.auxiliary, files.started] { try? FileManager.default.removeItem(at: old) }
    try needs.hardwareModel.dataRepresentation.write(to: files.model)
    try VZMacMachineIdentifier().dataRepresentation.write(to: files.identifier)
    _ = try VZMacAuxiliaryStorage(creatingStorageAt: files.auxiliary, hardwareModel: needs.hardwareModel)

    // An ASIF image only takes the room that is used, on every kind of drive.
    let tool = Process()
    tool.executableURL = URL(filePath: "/usr/sbin/diskutil")
    tool.arguments = ["image", "create", "blank", "--format", "ASIF", "--fs", "none", "--size", "\(gigabytes)G", files.disk.path]
    tool.standardOutput = FileHandle.nullDevice
    tool.standardError = FileHandle.nullDevice
    try tool.run()
    tool.waitUntilExit()
    if !FileManager.default.fileExists(atPath: files.disk.path) {
        // Before macOS 26: a plain file with holes.
        FileManager.default.createFile(atPath: files.disk.path, contents: nil)
        let handle = try FileHandle(forWritingTo: files.disk)
        try handle.truncate(atOffset: gigabytes << 30)
        try handle.close()
    }

}

@MainActor
func install(_ a: [String]) async throws {
    let files = Files(folder: URL(filePath: a[0]))
    let needs = requirements(try await VZMacOSRestoreImage.image(from: URL(filePath: a[1])))
    try prepare(files, needs, gigabytes: number(a[4]))
    let cpus = max(number(a[2]), UInt64(needs.minimumSupportedCPUCount))
    let memory = max(number(a[3]), needs.minimumSupportedMemorySize >> 20)
    let vm = VZVirtualMachine(configuration: try files.configuration(cpus: cpus, memory: memory, clipboard: false))
    let installer = VZMacOSInstaller(virtualMachine: vm, restoringFromImageAt: URL(filePath: a[1]))
    let watch = installer.progress.observe(\.fractionCompleted, options: [.initial, .new]) { p, _ in
        say(["done": Int(p.fractionCompleted * 1000), "total": 1000])
    }
    try await installer.install()
    watch.invalidate()
}

@MainActor
final class Runner: NSObject, NSApplicationDelegate, NSWindowDelegate, @preconcurrency VZVirtualMachineDelegate {
    let a: [String]
    let files: Files
    var vm: VZVirtualMachine!
    var window: NSWindow!
    let view = VZVirtualMachineView()

    init(_ a: [String]) {
        self.a = a
        files = Files(folder: URL(filePath: a[0]))
    }

    func applicationDidFinishLaunching(_: Notification) {
        do {
            vm = VZVirtualMachine(configuration: try files.configuration(cpus: number(a[3]), memory: number(a[4]), clipboard: a[5] == "1"))
        } catch { fail(error.localizedDescription) }
        vm.delegate = self
        view.virtualMachine = vm
        view.capturesSystemKeys = true
        view.automaticallyReconfiguresDisplay = true
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 800), styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.title = a[2]
        window.contentView = view
        window.delegate = self
        window.isReleasedWhenClosed = false
        window.collectionBehavior = .fullScreenPrimary
        window.center()
        window.makeKeyAndOrderFront(nil)
        menu()
        NSApp.activate()

        let options = VZMacOSVirtualMachineStartOptions()
        if #available(macOS 27, *), a.count > 6, !FileManager.default.fileExists(atPath: files.started.path) {
            let account = VZMacGuestProvisioningOptions()
            account.fullName = a[6]
            account.username = a[6].lowercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
            if account.username.isEmpty { account.username = "user" }
            account.password = "kennel"
            account.logsInAutomatically = true
            // An older macOS in the machine ignores this and shows its own assistant.
            try? options.setGuestProvisioning(account)
        }
        vm.start(options: options) { error in
            if let error { fail(error.localizedDescription) }
            FileManager.default.createFile(atPath: self.files.started.path, contents: nil)
            self.listen()
        }
    }

    func menu() {
        let app = NSMenu()
        app.addItem(withTitle: "Hide", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        app.addItem(withTitle: "Force off…", action: #selector(askOff), keyEquivalent: "q")
        let windows = NSMenu(title: "Window")
        windows.addItem(withTitle: "Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f")
        let bar = NSMenu()
        for m in [app, windows] {
            let item = NSMenuItem()
            item.submenu = m
            bar.addItem(item)
        }
        NSApp.mainMenu = bar
    }

    @objc func askOff() {
        let alert = NSAlert()
        alert.messageText = "Turn \(a[2]) off?"
        alert.informativeText = "Work that is not saved inside the machine is lost."
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Force Off").hasDestructiveAction = true
        alert.beginSheetModal(for: window) { if $0 == .alertSecondButtonReturn { exit(0) } }
    }

    func windowShouldClose(_: NSWindow) -> Bool { askOff(); return false }
    func applicationShouldTerminate(_: NSApplication) -> NSApplication.TerminateReply { askOff(); return .terminateCancel }
    func guestDidStop(_: VZVirtualMachine) { exit(0) }
    func virtualMachine(_: VZVirtualMachine, didStopWithError error: any Error) { fail(error.localizedDescription) }

    func answer(_ command: String, _ arguments: [String: Any]) -> [String: Any] {
        switch command {
        case "qmp_capabilities": break
        case "query-status": return ["return": ["status": "running"]]
        case "system_powerdown":
            do { try vm.requestStop() } catch { return ["error": ["desc": error.localizedDescription]] }
        case "system_reset":
            Task { @MainActor in
                do { try await vm.stop(); try await vm.start() } catch { fail(error.localizedDescription) }
            }
        case "quit": DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { exit(0) }
        case "screendump":
            guard let file = arguments["filename"] as? String, let picture = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return ["error": ["desc": "no picture"]] }
            view.cacheDisplay(in: view.bounds, to: picture)
            guard let png = picture.representation(using: .png, properties: [:]), (try? png.write(to: URL(filePath: file))) != nil else { return ["error": ["desc": "no picture"]] }
        default: return ["error": ["desc": "Unknown command: \(command)"]]
        }
        return ["return": [String: Any]()]
    }

    func listen() {
        let path = a[1]
        unlink(path)
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        guard path.utf8.count < MemoryLayout.size(ofValue: address.sun_path) else { fail("The path of the control socket is too long.") }
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: path.utf8) }
        let server = socket(AF_UNIX, SOCK_STREAM, 0)
        let bound = withUnsafePointer(to: &address) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.bind(server, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
        guard bound == 0, Darwin.listen(server, 8) == 0 else { fail("The control socket could not be opened.") }
        signal(SIGPIPE, SIG_IGN)
        Thread.detachNewThread {
            while true {
                let client = accept(server, nil, nil)
                if client < 0 { continue }
                Thread.detachNewThread {
                    guard let stream = fdopen(client, "r+") else { return }
                    func send(_ o: [String: Any]) {
                        let d = try! JSONSerialization.data(withJSONObject: o) + Data("\n".utf8)
                        _ = d.withUnsafeBytes { write(client, $0.baseAddress, d.count) }
                    }
                    send(["QMP": [String: Any]()])
                    var line: UnsafeMutablePointer<CChar>?
                    var size = 0
                    while getline(&line, &size, stream) > 0, let text = line {
                        guard let o = try? JSONSerialization.jsonObject(with: Data(String(cString: text).utf8)) as? [String: Any], let command = o["execute"] as? String else { break }
                        nonisolated(unsafe) let arguments = o["arguments"] as? [String: Any] ?? [:]
                        nonisolated(unsafe) var reply: [String: Any] = [:]
                        DispatchQueue.main.sync { MainActor.assumeIsolated { reply = self.answer(command, arguments) } }
                        send(reply)
                    }
                    free(line)
                    fclose(stream)
                }
            }
        }
    }
}

let a = Array(CommandLine.arguments.dropFirst())
switch (a.first, a.count) {
case ("latest", 1):
    Task { @MainActor in
        do {
            let image = try await VZMacOSRestoreImage.latestSupported
            let v = image.operatingSystemVersion
            say(["url": image.url.absoluteString, "version": "\(v.majorVersion).\(v.minorVersion)" + (v.patchVersion > 0 ? ".\(v.patchVersion)" : "")])
            exit(0)
        } catch { fail(error.localizedDescription) }
    }
    RunLoop.main.run()
case ("test", 2):
    Task { @MainActor in
        do {
            let files = Files(folder: URL(filePath: a[1]))
            try prepare(files, requirements(try await VZMacOSRestoreImage.latestSupported), gigabytes: 64)
            _ = try files.configuration(cpus: 4, memory: 4096, clipboard: true)
            exit(0)
        } catch { fail(error.localizedDescription) }
    }
    RunLoop.main.run()
case ("install", 6):
    Task { @MainActor in
        do { try await install(Array(a.dropFirst())); exit(0) } catch { fail(error.localizedDescription) }
    }
    RunLoop.main.run()
case ("run", 7...8):
    MainActor.assumeIsolated {
        let runner = Runner(Array(a.dropFirst()))
        NSApplication.shared.setActivationPolicy(.regular)
        NSApplication.shared.delegate = runner
        withExtendedLifetime(runner) { NSApplication.shared.run() }
    }
default:
    fail("usage: kennel-macos latest | test | install | run")
}
