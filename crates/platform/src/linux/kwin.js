// Runs inside KWin. Plasma 6 names come first, Plasma 5 names are the fallback.
(function () {
    var ask = ASK;
    var list = workspace.stackingOrder || (workspace.windowList ? workspace.windowList() : workspace.clientList());
    var active = workspace.activeWindow || workspace.activeClient;
    var id = function (w) { return String(w.internalId); };
    var box = function (r) { return { x: r.x, y: r.y, width: r.width, height: r.height }; };
    var answer = { error: "gone" };
    var find = function () { for (var i = 0; i < list.length; i++) if (id(list[i]) === ask.window) return list[i]; return null; };
    var describe = function (w, place) {
        return {
            id: id(w), title: String(w.caption), app: String(w.desktopFileName || w.resourceClass), name: String(w.resourceName), pid: w.pid,
            active: !!active && id(active) === id(w), minimized: w.minimized, above: w.keepAbove, place: place, frame: box(w.frameGeometry)
        };
    };
    try {
        if (ask.what === "windows") {
            answer = [];
            for (var i = 0; i < list.length; i++) if (list[i].normalWindow && !list[i].skipTaskbar) answer.push(describe(list[i], i + 1));
        } else if (ask.what === "pointer") {
            answer = { x: workspace.cursorPos.x, y: workspace.cursorPos.y };
        } else if (ask.what === "displays") {
            answer = [];
            var screens = workspace.screens, count = screens ? screens.length : workspace.numScreens;
            for (var s = 0; s < count; s++) {
                var screen = screens ? screens[s] : s;
                answer.push({
                    id: screens ? screen.name : "screen-" + s, scale: (screens && screen.devicePixelRatio) || 1,
                    frame: box(screens ? screen.geometry : workspace.clientArea(KWin.ScreenArea, s, workspace.currentDesktop)),
                    work: box(workspace.clientArea(KWin.MaximizeArea, screen, workspace.currentDesktop))
                });
            }
        } else {
            var w = find();
            if (w && ask.what === "focus") {
                if (w.minimized) w.minimized = false;
                if (workspace.activeWindow !== undefined) workspace.activeWindow = w; else workspace.activeClient = w;
                answer = {};
            } else if (w && ask.what === "above") {
                w.keepAbove = ask.on;
                answer = {};
            } else if (w && ask.what === "place") {
                if (w.fullScreen) w.fullScreen = false;
                w.setMaximize(false, false);
                if (w.tile) w.tile = null;
                w.frameGeometry = { x: ask.x, y: ask.y, width: ask.w, height: ask.h };
                answer = {};
            }
        }
    } catch (e) { answer = { error: String(e) }; }
    callDBus(ask.to, "/", "bloodshed.Reply", "Answer", JSON.stringify(answer));
})();
