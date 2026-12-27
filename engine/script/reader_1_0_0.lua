-- Lecteur d'histoires : couverture → menu des chapitres à la molette → lecture.
--
-- Les événements (molette, bouton retour, fin de piste) ne font que lever un drapeau ;
-- tout le travail se fait dans tick(). La Flam se bloque quand on change d'écran ou de
-- piste depuis l'un de ses rappels.

local reader = {}

local TICK = 50 -- ms
local OPEN_DELAY = 300 -- ms : ignore le clic qui a ouvert l'histoire
local SAVE_EVERY = 10 -- s
local RIGHT, LEFT, ENTER = 19, 20, 10

local story
local container, picture, source, timer
local screen_name -- "cover", "menu" ou "play"
local chapter = 1
local elapsed = 0
local steps, clicked, back = 0, false, false
local track -- { path, started, ended, position, seek }
local paused = false
local saved = {} -- reprise : { chapter, position }

local trace = {}
local function log(text)
    if story.trace then
        trace[#trace + 1] = current_time() .. " " .. text
        pcall(progression.save, "trace", trace)
    end
end

local function save(position)
    saved = { chapter = chapter, position = position }
    pcall(progression.save, "resume", saved)
end

local function load_saved()
    local ok, data = pcall(progression.load, "resume")
    if ok and type(data) == "table" and story.chapters[data.chapter] then
        saved = data
        chapter = data.chapter
    end
end

local function show(name)
    -- L'ancienne image reste référencée jusqu'au remplacement : LVGL ne la retient pas.
    local new = Global.load_image(name)
    lv.img.set_src(picture, new)
    source = new
    collectgarbage("collect")
end

local function play(path, seek)
    paused = false
    local this = { path = path, position = 0, seek = seek }
    track = this
    Global.requestAudioPlay({
        path = path,
        priority = true,
        showPause = false,
        AFCb = function(state, second)
            this.calls = (this.calls or 0) + 1
            if this.calls <= 4 or state ~= "play" then
                log(state .. " " .. tostring(second) .. " " .. path .. " " .. tostring(audio.get_status())
                    .. " " .. tostring(audio.duration()))
            end
            if state == "stop" then
                -- Avant tout « play », c'est la fin de la piste précédente.
                if this.started then this.ended = true end
            else
                this.started = true
                if type(second) == "number" and not this.seek then this.position = second end
            end
        end,
    })
end

local function open(name)
    log("open " .. name .. " " .. chapter)
    screen_name = name
    elapsed, steps, clicked, back = 0, 0, false, false
    if name == "cover" then
        play("title.mp3")
        show("cover.lif")
    elseif name == "menu" then
        play(story.chapters[chapter].title)
        show(story.chapters[chapter].image)
    else
        local position = saved.chapter == chapter and saved.position or 0
        play(story.chapters[chapter].sound, position > 0 and position or nil)
        save(position)
        show(story.chapters[chapter].image)
    end
end

local function leave()
    log("leave")
    Global.requestAudioStop(true, true)
    -- Rien n'est nettoyé : la Flam réaffiche cet écran si on rouvre l'histoire.
    goto_library()
end

local function tick_menu()
    if steps ~= 0 then
        chapter = (chapter - 1 + steps) % #story.chapters + 1
        open("menu")
    elseif clicked then
        open("play")
    elseif back then
        back = false
        leave()
    end
end

local function tick_play()
    if track.seek and track.started and audio.get_status() == "play" then
        -- Changer de position pendant la lecture bloque la Flam : pause d'abord.
        local length = audio.duration() or 0
        if track.seek < length - 3 then
            audio.pause()
            audio.seek(track.seek)
            audio.play()
            track.position = track.seek
        end
        log("seek " .. track.seek)
        track.seek = nil
    end
    if back then
        save(track.seek or track.position)
        open("menu")
    elseif track.ended then
        local last = chapter == #story.chapters
        -- Ne pas enchaîner après une piste illisible.
        local chain = story.chain and not last and track.started
        chapter = last and 1 or chapter + 1
        save(0)
        open(chain and "play" or "menu")
    elseif clicked then
        clicked = false
        if paused then audio.play() else audio.pause() end
        paused = not paused
        save(track.seek or track.position)
        log(paused and "pause" or "resume")
    elseif saved.position + SAVE_EVERY <= track.position then
        save(track.position)
    end
    steps = 0
end

-- Une piste illisible ne donne jamais « play » : sans son pendant 3 s, on la dit finie.
local function check_silence()
    if track.started or Global.audioDelayPath ~= nil or audio.get_status() ~= "stop" then
        track.silence = 0
    else
        track.silence = (track.silence or 0) + TICK
        if track.silence >= 3000 then track.ended = true end
    end
end

local function tick()
    elapsed = elapsed + TICK
    check_silence()
    if elapsed < OPEN_DELAY then
        steps, clicked = 0, false
    end
    if screen_name == "cover" then
        if back then
            back = false
            leave()
        elseif clicked or steps ~= 0 or track.ended then
            open("menu")
        end
    elseif screen_name == "menu" then
        tick_menu()
    else
        tick_play()
    end
end

local function on_key(event)
    local key = lv.event.get_key_value(event)
    key = key and string.byte(key)
    log("key " .. tostring(key))
    if key == RIGHT then
        steps = steps + 1
    elseif key == LEFT then
        steps = steps - 1
    elseif key == ENTER then
        clicked = true
    end
end

local function on_click()
    log("click")
    clicked = true
end

function reader.create()
    story = require("story")
    if story.trace then
        local ok, old = pcall(progression.load, "trace")
        if ok and type(old) == "table" and #old < 200 then trace = old end
        log("start")
    end
    load_saved()

    lv.obj.clean(window)
    lv.group.set_editing(document, true)
    container = lv.obj.new(window)
    lv.obj.remove_style_all(container)
    lv.obj.set_size(container, Global.visual_width, Global.visual_height)
    lv.obj.clear_flag(container, lv.OBJ_FLAG_SCROLLABLE)
    lv.obj.add_event_cb(container, on_key, lv.EVENT_KEY)
    lv.obj.add_event_cb(container, on_click, lv.EVENT_CLICKED)
    lv.group.add_obj(document, container)
    picture = lv.img.new(container)
    lv.obj.remove_style_all(picture)
    lv.obj.set_pos(picture, 0, 0)

    back_callback = function()
        log("back")
        back = true
    end
    -- Une piste seule n'a pas de menu : sa couverture, titre lu, en tient lieu.
    open(#story.chapters > 1 and "cover" or "menu")
    timer = lv.timer.new(tick, TICK, nil)
end

function reader.clean()
    lv.timer.del(timer)
    lv.group.remove_all_objs(document)
    lv.obj.clean(window)
end

return reader
