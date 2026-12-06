// the script interpreter Peptide puts inside SSF2: the same one Fraymakers runs its content
// with, so a line typed at the debugger means the same thing on both engines.
//
// built by build.sh into peptide_interp.swf, which is checked in (a checkout needs no Haxe).
// its code block is added to the patched game file, and the bridge's EV verb calls `eval`.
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
        v.set("lookup", function(name:String):Dynamic {
            return try flash.system.ApplicationDomain.currentDomain.getDefinition(name) catch (e:Dynamic) null;
        });
    }

    // the bridge's protocol is one line: a line break travels as \x01, both ways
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
    // there only while some script is listening
    public static function hook(name:String, self:Dynamic, a:Dynamic, b:Dynamic):Void {
        if (interp == null) return;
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
            if (once != true) return false;
            if (untyped recoloured[picture] == palette) return true;
            untyped recoloured[picture] = palette;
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
        recoloured = null;
    }

    // the one set of options a ground query with none of its own reads. the query fills in
    // the same values each time and only reads them, so every such query can share it
    public static function groundOptions():Dynamic {
        if (groundAsk == null) groundAsk = {};
        return groundAsk;
    }

    static function main() {}
}
