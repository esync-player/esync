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

    m.tasks = []
    m.top.observeField("server", "startVideo")
    m.top.observeField("reload", "startVideo")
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

sub showWaiting()
    m.status.text = "Waiting for the visualizer from eSync on your PC..."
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
        send("next", "Next preset")
    else if key = "left"
        send("prev", "Previous preset")
    else if key = "OK"
        send("random", "Random preset")
    else if key = "up"
        send("lock", "Preset lock on/off")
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
