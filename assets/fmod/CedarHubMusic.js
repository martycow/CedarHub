// Written by CedarHub. It builds one music event in FMOD Studio.
//
// Put this file into the Scripts folder of the FMOD project (or of FMOD Studio), press
// Scripts > Reload, then Scripts > CedarHub > the name of the piece. It only adds: an event
// that is there already is left alone, and the new one gets a number after its name.
//
// The game sets two global parameters: "Music State" (by its label) and "Music Intensity"
// (0 to 1).

(function () {
    var data = /*CEDARHUB_DATA*/ null;

    function parameter(name, definition) {
        var found = studio.project.lookup("parameter:/" + name);
        if (found) {
            return found.parameter;
        }
        definition.name = name;
        var made = studio.project.workspace.addGameParameter(definition);
        made.isGlobal = true;
        return made;
    }

    // The state labels of every piece share one parameter; a label that is missing is added.
    function stateParameter() {
        var names = data.states.map(function (s) { return s.name; });
        var p = parameter("Music State", { type: studio.project.parameterType.UserEnumeration, min: 0, max: names.length - 1, enumerationLabels: names });
        var labels = p.enumerationLabels.slice();
        names.forEach(function (n) { if (labels.indexOf(n) < 0) { labels.push(n); } });
        if (labels.length !== p.enumerationLabels.length) {
            p.enumerationLabels = labels;
            p.maximum = labels.length;
        }
        return p;
    }

    function folder(parent, name) {
        var there = parent.items.filter(function (i) { return i.name === name && i.isOfType("EventFolder"); })[0];
        if (there) {
            return there;
        }
        var made = studio.project.create("EventFolder");
        made.name = name;
        made.folder = parent;
        return made;
    }

    function freeName(path, name) {
        var n = 1, at = name;
        while (studio.project.lookup("event:/" + path + "/" + at)) {
            n += 1;
            at = name + " " + n;
        }
        return at;
    }

    function sound(file) {
        var audio = studio.project.importAudioFile(data.folder + "/" + file);
        if (!audio) {
            throw new Error("FMOD Studio could not read " + data.folder + "/" + file);
        }
        return audio;
    }

    function build() {
        var workspace = studio.project.workspace;
        var state = stateParameter();
        var intensity = parameter("Music Intensity", { type: studio.project.parameterType.User, min: 0, max: 1 });
        var event = workspace.addEvent(freeName("Music", data.name), false);
        event.folder = folder(workspace.masterEventFolder, "Music");
        var stateProxy = event.addGameParameter(state);
        var intensityProxy = event.addGameParameter(intensity);

        var tempoTrack = event.addMarkerTrack();
        var tempo = studio.project.create("TempoMarker");
        tempo.position = 0;
        tempo.tempo = data.bpm;
        tempo.timeSignatureNumerator = data.beats;
        tempo.timeSignatureDenominator = 4;
        tempo.timeline = event.timeline;
        tempo.markerTrack = tempoTrack;

        var loops = data.states.map(function (s) {
            return tempoTrack.addRegion(s.at, s.length, s.name, studio.project.regionLoopMode.Looping);
        });

        data.parts.forEach(function (p) {
            if (!p.files.some(function (f) { return f; })) {
                return;
            }
            var track = event.addGroupTrack(p.name);
            track.mixerGroup.volume = p.volume;
            p.files.forEach(function (file, i) {
                if (!file) {
                    return;
                }
                var s = data.states[i];
                var single = track.addSound(event.timeline, "SingleSound", s.at, s.length);
                single.audioFile = sound(file);
            });
            if (p.from > 0) {
                var curve = track.mixerGroup.addAutomator("volume").addAutomationCurve(intensityProxy);
                curve.addAutomationPoint(0, -80);
                curve.addAutomationPoint(p.from, -80);
                curve.addAutomationPoint(p.to, p.volume);
                if (p.to < 1) {
                    curve.addAutomationPoint(1, p.volume);
                }
            }
        });

        // From every state to every other one: a marker at each beat, bar or end of the loop,
        // whichever the state asked for, that jumps only while the game asks for that state.
        var beat = 60 / data.bpm;
        var labels = state.enumerationLabels;
        data.states.forEach(function (to, n) {
            var track = event.addMarkerTrack();
            var value = labels.indexOf(to.name);
            data.states.forEach(function (from, i) {
                if (i === n) {
                    return;
                }
                var step = to.enter === "beat" ? beat : to.enter === "bar" ? beat * data.beats : from.length;
                var count = Math.round(from.length / step);
                for (var k = 1; k <= count; k += 1) {
                    // Just before the end: at the end itself the loop would go round first.
                    var at = from.at + (k === count ? from.length - 0.005 : k * step);
                    var marker = track.addTransitionMarker(at, loops[n]);
                    marker.addParameterCondition(state, value, value);
                }
            });
        });

        // A stinger is an event of its own, played by the game when the state begins.
        data.states.forEach(function (s) {
            if (!s.stinger) {
                return;
            }
            var audio = sound(s.stinger);
            var one = workspace.addEvent(freeName("Music", data.name + " " + s.name + " stinger"), false);
            one.folder = event.folder;
            one.addGroupTrack("Stinger").addSound(one.timeline, "SingleSound", 0, audio.length).audioFile = audio;
        });
        return event.getPath();
    }

    function run() {
        try {
            var path = build();
            studio.system.print("CedarHub: made " + path + ". Assign it to a bank, then build.");
        } catch (e) {
            studio.system.error("CedarHub: " + e);
        }
    }

    if (studio.menu && studio.menu.addMenuItem) {
        studio.menu.addMenuItem({ name: "CedarHub\\" + data.name, execute: run });
    }
    // Set by a script that runs this one without a menu.
    if (studio.cedarhubRun) {
        run();
    }
}());
