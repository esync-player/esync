' eSync Visualizer: plays the visualizer stream your PC makes.
' The PC's address comes from the launch ("server" parameter), else from
' the last launch, else the address baked in when the PC installed it.
sub Main(args as Dynamic)
    screen = CreateObject("roSGScreen")
    port = CreateObject("roMessagePort")
    screen.setMessagePort(port)
    input = CreateObject("roInput")
    input.setMessagePort(port)
    scene = screen.CreateScene("MainScene")
    screen.show()

    reg = CreateObject("roRegistrySection", "rbsync")
    server = ""
    if args <> invalid and args.server <> invalid then server = args.server
    if server = "" then server = reg.Read("server")
    if server = "" then server = "@@SERVER@@"
    reg.Write("server", server)
    reg.Flush()
    scene.server = server

    while true
        msg = wait(0, port)
        t = type(msg)
        if t = "roSGScreenEvent"
            if msg.isScreenClosed() then return
        else if t = "roInputEvent"
            ' Launched again while already open ("Send to TV" pressed again).
            info = msg.GetInfo()
            if info <> invalid and info.server <> invalid and info.server <> ""
                reg.Write("server", info.server)
                reg.Flush()
                scene.server = info.server
            end if
            scene.reload = true
        end if
    end while
end sub
