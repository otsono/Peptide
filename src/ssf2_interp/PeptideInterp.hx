// the script interpreter Peptide puts inside SSF2: the same one Fraymakers runs its content
// with, so a line typed at the debugger means the same thing on both engines.
//
// built by build.sh into peptide_interp.swf, which is checked in (a checkout needs no Haxe).
// its code block is added to the patched game file, and the link's EV verb calls `eval`.
// an interpreter whose objects can be taught names: a method, a readable or a writable member
// a script declares for every object (`extend`, `extendGet`, `extendSet`). this is how the
// game's own objects come to answer the names the other engine's objects have, in a script
// file and not in here.
class Extending extends hscript.Interp {
    public var methods:Map<String, Dynamic> = new Map();
    public var getters:Map<String, Dynamic> = new Map();
    public var setters:Map<String, Dynamic> = new Map();

    // a member the object's own code names through a namespace of its class (protected, private):
    // a class of a package Peptide prepared answers `__pg` / `__ps` for it, from inside the class
    function hidden(o:Dynamic, f:String):Dynamic {
        if (o == null) return null;
        var pg:Dynamic = try Reflect.getProperty(o, "__pg") catch (e:Dynamic) null;
        if (pg == null) return null;
        return try pg(f) catch (e:Dynamic) null;
    }

    // the object's own member wins, a hidden one included: a taught name fills in where the object has none
    override function get(o:Dynamic, f:String):Dynamic {
        var v = super.get(o, f);
        if (v == null) v = hidden(o, f);
        if (v == null) {
            var g = getters.get(f);
            if (g != null) return g(o);
        }
        return v;
    }

    override function set(o:Dynamic, f:String, v:Dynamic):Dynamic {
        var s = setters.get(f);
        if (s != null && get(o, f) == null) { s(o, v); return v; }
        if (super.get(o, f) == null && hidden(o, f) != null) {
            var ps:Dynamic = try Reflect.getProperty(o, "__ps") catch (e:Dynamic) null;
            if (ps != null) { ps(f, v); return v; }
        }
        return super.set(o, f, v);
    }

    override function fcall(o:Dynamic, f:String, args:Array<Dynamic>):Dynamic {
        var m = methods.get(f);
        if (m != null && get(o, f) == null) return Reflect.callMethod(null, m, [o].concat(args));
        return super.fcall(o, f, args);
    }
}

class PeptideInterp {
    static var interp:Extending;
    static var parser:hscript.Parser;

    static function boot():Void {
        if (interp != null) return;
        interp = new Extending();
        parser = new hscript.Parser();
        parser.allowTypes = true;
        parser.allowJSON = true;
        var v = interp.variables;
        v.set("Math", Math);
        v.set("Std", Std);
        v.set("Reflect", Reflect);
        v.set("Type", Type);
        v.set("StringTools", StringTools);
        v.set("extend", function(name:String, f:Dynamic) { interp.methods.set(name, f); });
        v.set("extendGet", function(name:String, f:Dynamic) { interp.getters.set(name, f); });
        v.set("extendSet", function(name:String, f:Dynamic) { interp.setters.set(name, f); });
        // a member by its own name, past anything taught: what the teaching itself reads with
        v.set("raw", function(o:Dynamic, name:String):Dynamic {
            return try Reflect.getProperty(o, name) catch (e:Dynamic) null;
        });
        v.set("rawSet", function(o:Dynamic, name:String, value:Dynamic) { Reflect.setProperty(o, name, value); });
        // a class of the game by its full name: how a prelude script reaches the engine
        // a developer's method timers (PEPTIDE_PROFILE)
        v.set("profReport", profReport);
        v.set("profReset", profReset);
        v.set("ftStart", ftStart);
        v.set("filtersReport", filtersReport);
        v.set("ftReport", ftReport);
        v.set("lookup", function(name:String):Dynamic {
            return try flash.system.ApplicationDomain.currentDomain.getDefinition(name) catch (e:Dynamic) null;
        });
    }

    // the link's protocol is one line: a line break travels as \x01, both ways
    public static function eval(src:String):String {
        boot();
        var out:String;
        try {
            var before = interp.variables.get("__each");
            if (before != null) before();
            out = Std.string(interp.execute(parser.parseString(StringTools.replace(src, "\x01", "\n"))));
        } catch (e:Dynamic) {
            out = "ERR " + Std.string(e);
        }
        return StringTools.replace(StringTools.replace(out, "\r", ""), "\n", "\x01");
    }

    // what a hook point in the game calls (hooks.jsonc): `__emit` is the script's own function,
    // called only while some script listens to this hook (`__listening` holds "|NAME|" for it)
    public static function hook(name:String, self:Dynamic, a:Dynamic, b:Dynamic):Void {
        if (interp == null) return;
        var listening:String = interp.variables.get("__listening");
        if (listening == null || listening.indexOf("|" + name + "|") < 0) return;
        var emit = interp.variables.get("__emit");
        if (emit == null) return;
        try {
            var before = interp.variables.get("__each");
            if (before != null) before();
            emit(name, self, a, b);
        } catch (e:Dynamic) {
            var said:Array<String> = interp.variables.get("__hookErrors");
            if (said != null && said.length < 20) said.push(name + ": " + Std.string(e));
        }
    }

    // ---- overrides (injections/overrides.rs) ----
    // a script's version of one of the game's methods is a script function kept under `key`.
    // an override point at the top of the game's method asks `wants` and, on a yes, calls `run`
    // in the method's place.

    // the script's function asked for the game's own method: its next call goes straight through
    static var passing:Bool = false;

    public static function wants(key:String):Bool {
        if (passing) {
            passing = false;
            return false;
        }
        return interp != null && interp.variables.exists(key);
    }

    // `original` is the game's own method, bound to its object: what `super` runs.
    // a script function that throws is said so, and the game's own method runs
    public static function run(key:String, self:Dynamic, original:Dynamic,
            a0:Dynamic, a1:Dynamic, a2:Dynamic, a3:Dynamic, a4:Dynamic, a5:Dynamic):Dynamic {
        var taken:Int = untyped original.length;
        var args:Array<Dynamic> = [a0, a1, a2, a3, a4, a5].slice(0, taken);
        var gameOwn = Reflect.makeVarArgs(function(given:Array<Dynamic>):Dynamic {
            passing = true;
            return Reflect.callMethod(self, original, given);
        });
        try {
            var before = interp.variables.get("__each");
            if (before != null) before();
            var script = interp.variables.get(key);
            return Reflect.callMethod(null, script, [self, gameOwn].concat(args));
        } catch (e:Dynamic) {
            var said:Array<String> = interp.variables.get("__hookErrors");
            if (said != null && said.length < 20) said.push(key + ": " + Std.string(e));
            return gameOwn(args);
        }
    }

    // ---- engine slowdown fixes (a native part) ----
    // the game asks these from its own code, compiled, so a call costs what a call of its own does.
    // everything is made on first use: nothing here runs before the game calls it.

    // the palette each picture was last recoloured with. weak, so a picture the game lets go
    // of is forgotten with it
    static var recoloured:flash.utils.Dictionary;
    // whether recolouring twice with a palette gives what once does, worked out once for each
    static var settled:flash.utils.Dictionary;
    static var groundAsk:Dynamic;

    // true when recolouring `picture` with `palette` again would change nothing: it was the
    // last palette put on it, nothing has put the picture back since (`recolourReset`), and
    // no colour the palette writes is one it also replaces
    public static function recolourDone(picture:Dynamic, palette:Dynamic):Bool {
        try {
            if (picture == null || palette == null) return false;
            if (recoloured == null) {
                recoloured = new flash.utils.Dictionary(true);
                settled = new flash.utils.Dictionary(true);
            }
            var once:Dynamic = untyped settled[palette];
            if (once == null) {
                once = settlesInOnePass(palette);
                untyped settled[palette] = once;
            }
            if (once != true) { if (profCalls != null) prof("recolour: palette does not settle", 0); return false; }
            if (untyped recoloured[picture] == palette) { if (profCalls != null) prof("recolour: skipped", 0); return true; }
            untyped recoloured[picture] = palette;
            if (profCalls != null) prof("recolour: done fresh", 0);
            return false;
        } catch (e:Dynamic) {
            return false;
        }
    }

    static function settlesInOnePass(palette:Dynamic):Bool {
        var from:Array<Dynamic> = palette.colors;
        var to:Array<Dynamic> = palette.replacements;
        if (from == null || to == null || to.length < from.length) return false;
        for (i in 0...from.length) {
            if (from[i] == to[i]) continue;
            for (j in 0...from.length) {
                if (from[j] != to[j] && from[j] == to[i]) return false;
            }
        }
        return true;
    }

    // pictures were put back to their first colours: nothing is known about any of them
    public static function recolourReset():Void {
        if (profCalls != null) prof("recolour: reset", 0);
        recoloured = null;
    }

    // the one set of options a ground query with none of its own reads. the query fills in
    // the same values each time and only reads them, so every such query can share it
    public static function groundOptions():Dynamic {
        if (groundAsk == null) groundAsk = {};
        return groundAsk;
    }

    // a developer's timers (PEPTIDE_PROFILE): calls and milliseconds by method, since the last reset
    static var profCalls:Map<String, Int>;
    static var profMs:Map<String, Float>;
    static var profFrom:Int = 0;
    static var profFirst:Map<String, Int>;
    static var profLast:Map<String, Int>;
    public static function prof(id:String, ms:Float):Void {
        if (profCalls == null) { profCalls = new Map(); profMs = new Map(); profFrom = flash.Lib.getTimer(); }
        // (measuring memory: a collection during the call reads as a large drop, not a cost of it)
        if (ms < -100000) { prof(id + " (collected during)", 0); return; }
        var n = profCalls.get(id);
        profCalls.set(id, n == null ? 1 : n + 1);
        var now = flash.Lib.getTimer();
        if (profFirst == null) { profFirst = new Map(); profLast = new Map(); }
        if (!profFirst.exists(id)) profFirst.set(id, now);
        profLast.set(id, now);
        var t = profMs.get(id);
        profMs.set(id, t == null ? ms : t + ms);
    }
    public static function profReset():Void { profCalls = null; profMs = null; profFirst = null; profLast = null; }
    // "id calls ms" a line, most time first, and the time since the reset
    public static function profReport():String {
        if (profCalls == null) return "nothing timed";
        var ids = [for (k in profMs.keys()) k];
        ids.sort(function(a, b) return profMs.get(b) > profMs.get(a) ? 1 : (profMs.get(b) < profMs.get(a) ? -1 : 0));
        var out = ["over " + (flash.Lib.getTimer() - profFrom) + " ms"];
        for (k in ids) out.push(k + " " + profCalls.get(k) + " " + Math.round(profMs.get(k))
            + (profFirst != null && profFirst.exists(k) ? " first " + (profFirst.get(k) - profFrom) + " last " + (profLast.get(k) - profFrom) : ""));
        return out.join("\n");
    }

    // a developer's frame clock: how long each frame took, start to start, drawing included
    static var ftList:Array<Int>;
    static var ftLast:Int = 0;
    // the game's own stage (this library's root is never put on it)
    static function gameStage():Dynamic {
        var main:Dynamic = try flash.system.ApplicationDomain.currentDomain.getDefinition("com.mcleodgaming.ssf2.Main") catch (e:Dynamic) null;
        return main != null && main.Root != null ? main.Root.stage : null;
    }
    public static function ftStart():String {
        var st:Dynamic = gameStage();
        if (st == null) return "no stage";
        ftList = [];
        ftLast = flash.Lib.getTimer();
        st.addEventListener(flash.events.Event.ENTER_FRAME, ftTick);
        return "started";
    }
    // memory each frame too: a frame where it dropped is one the collector ran in
    static var ftMem:Array<Float>;
    static function ftTick(_:Dynamic):Void {
        var t = flash.Lib.getTimer();
        ftList.push(t - ftLast);
        if (ftMem == null) ftMem = [];
        ftMem.push(flash.system.System.totalMemoryNumber);
        ftLast = t;
    }
    // frames, mean, 50/90/99th, worst, and how many took past 33 ms (a 30 fps frame) and 50 ms
    public static function ftReport():String {
        var st:Dynamic = gameStage();
        if (st != null) st.removeEventListener(flash.events.Event.ENTER_FRAME, ftTick);
        if (ftList == null || ftList.length < 2) return "no frames";
        var l = ftList.slice(1);
        var sum = 0.0;
        for (x in l) sum += x;
        var s = l.copy();
        s.sort(function(a, b) return a - b);
        var at = function(p:Float) return s[Std.int(Math.min(s.length - 1, Math.floor(p * s.length)))];
        var over33 = 0, over50 = 0;
        for (x in l) { if (x > 33) over33++; if (x > 50) over50++; }
        // the slow frames (past 25 ms): how long, and how much memory changed in that frame
        var slow = [];
        var gcAll = 0, gcSlow = 0, allocSum = 0.0, allocN = 0;
        for (i in 1...ftList.length) {
            var d = ftMem[i] - ftMem[i - 1];
            if (d < -1000000) gcAll++; else { allocSum += d; allocN++; }
            if (ftList[i] > 25) { slow.push(ftList[i] + "ms/" + Math.round(d / 1048576) + "MB"); if (d < -1000000) gcSlow++; }
        }
        var tail = " | memory drops (collections) " + gcAll + ", of them in slow frames " + gcSlow
            + " | grows " + Math.round(allocSum / Math.max(1, allocN) / 1024) + " KB a frame | slow: " + slow.join(" ");
        ftMem = null;
        return "frames " + l.length + " mean " + Math.round(sum / l.length * 100) / 100 + " p50 " + at(0.5) + " p90 " + at(0.9)
            + " p99 " + at(0.99) + " max " + s[s.length - 1] + " over33 " + over33 + " over50 " + over50 + tail;
    }

    // a developer's look at the display tree: every object carrying filters, by its path of
    // names, the filters' kinds, whether it is cached as a bitmap, and how many there are
    public static function filtersReport():String {
        var st:Dynamic = gameStage();
        if (st == null) return "no stage";
        var found = new Map<String, Int>();
        var total = 0, objects = 0;
        function walk(o:Dynamic, path:String, depth:Int) {
            objects++;
            var f:Array<Dynamic> = try o.filters catch (e:Dynamic) null;
            if (f != null && f.length > 0) {
                var kinds = [for (x in f) Type.getClassName(Type.getClass(x)).split(".").pop()];
                var key = path + " [" + kinds.join(",") + (o.cacheAsBitmap ? " cached" : "") + (o.visible ? "" : " hidden") + "]";
                found.set(key, (found.exists(key) ? found.get(key) : 0) + 1);
                total++;
            }
            var n:Int = try o.numChildren catch (e:Dynamic) 0;
            if (depth < 12) for (i in 0...n) {
                var c:Dynamic = try o.getChildAt(i) catch (e:Dynamic) null;
                if (c != null) walk(c, path + "/" + (c.name == null ? "?" : c.name), depth + 1);
            }
        }
        walk(st, "", 0);
        var out = ["objects " + objects + ", filtered " + total];
        for (k in found.keys()) out.push(found.get(k) + "x " + k);
        return out.join("\n");
    }

    static function main() {}
}
