sub init()
    m.top.backgroundColor = "0x000000FF"
    m.top.backgroundURI = ""
    m.video = m.top.findNode("video")
    m.status = m.top.findNode("status")
    m.toastBg = m.top.findNode("toastBg")
    m.toast = m.top.findNode("toast")
    m.video.observeField("state", "onState")

    m.retry = CreateObject("roSGNode", "Timer")
    m.retry.duration = 2
    m.retry.observeField("fire", "startVideo")
    m.toastTimer = CreateObject("roSGNode", "Timer")
    m.toastTimer.duration = 2
    m.toastTimer.observeField("fire", "hideToast")

    ' Held back to stay in step with the other rooms.
    m.holdTimer = CreateObject("roSGNode", "Timer")
    m.holdTimer.observeField("fire", "endHold")
    m.paused = false

    m.tasks = []
    m.top.observeField("server", "startVideo")
    m.top.observeField("reload", "startVideo")
    m.top.observeField("cmd", "onCmd")
    m.top.setFocus(true)
end sub

sub startVideo()
    if m.top.server = "" then return
    m.retry.control = "stop"
    showWaiting()
    content = CreateObject("roSGNode", "ContentNode")
    content.url = m.top.server + "/tv/live.m3u8"
    content.streamFormat = "hls"
    content.live = true
    m.video.content = content
    m.video.control = "play"
end sub

' From eSync on the PC (see tv.rs): "pause:0", "restart:0", "hold:<ms>".
sub onCmd()
    parts = m.top.cmd.Split(":")
    a = parts[0]
    ms = 0
    if parts.count() > 1 then ms = parts[1].ToInt()
    if a = "pause"
        ' The music paused on the PC: stop on the same note.
        m.paused = true
        m.holdTimer.control = "stop"
        m.video.control = "pause"
    else if a = "restart"
        ' Playing again (or it jumped): pick the stream up afresh.
        m.paused = false
        m.holdTimer.control = "stop"
        startVideo()
    else if a = "hold" and ms > 0 and not m.paused
        ' This TV is ahead of the others: wait a moment.
        m.video.control = "pause"
        m.holdTimer.duration = ms / 1000.0
        m.holdTimer.control = "start"
    end if
end sub

sub endHold()
    if not m.paused then m.video.control = "resume"
end sub

sub showWaiting()
    m.status.text = "Waiting for eSync on your PC..."
    m.status.visible = true
end sub

sub onState()
    s = m.video.state
    if s = "playing"
        m.status.visible = false
    else if s = "error" or s = "finished"
        showWaiting()
        m.retry.control = "start"
    end if
end sub

sub send(action as String, label as String)
    task = CreateObject("roSGNode", "ControlTask")
    task.url = m.top.server + "/control?a=" + action
    task.control = "RUN"
    ' Keep a few alive so they finish.
    m.tasks.push(task)
    if m.tasks.count() > 8 then m.tasks.shift()
    if label <> ""
        m.toast.text = label
        m.toastBg.visible = true
        m.toastTimer.control = "stop"
        m.toastTimer.control = "start"
    end if
end sub

sub hideToast()
    m.toastBg.visible = false
end sub

function onKeyEvent(key as String, press as Boolean) as Boolean
    if not press then return false
    if key = "right"
        send("next", "Next visualizer")
    else if key = "left"
        send("prev", "Previous visualizer")
    else if key = "OK"
        send("random", "Random visualizer")
    else if key = "up"
        send("lock", "Stay on this visualizer on/off")
    else if key = "down"
        send("fav", "Favorite on/off")
    else if key = "play"
        send("toggle", "Play / pause")
    else if key = "fastforward"
        send("track_next", "Next song")
    else if key = "rewind"
        send("track_prev", "Previous song")
    else if key = "replay"
        startVideo()
    else
        return false
    end if
    return true
end function
