// the script interpreter for an injection's Peptide-side script: the same one the games run,
// built for the app's page, so an injection is one language on both of its sides.
//
// built by build.sh into peptide_side.js, which is checked in (a checkout needs no Haxe).
// the app puts it in the hidden frame each Peptide-side script runs in.

// a name the script has not made itself is the page's own: WebSocket, fetch, JSON, setTimeout,
// and `peptide`, the way to the game. that is the script's whole route out.
class PageInterp extends hscript.Interp {
    override function resolve(name:String):Dynamic {
        if (variables.exists(name)) return variables.get(name);
        var ofPage:Dynamic = js.Syntax.code("globalThis[{0}]", name);
        if (js.Syntax.strictNeq(ofPage, js.Lib.undefined)) return ofPage;
        return super.resolve(name);
    }
}

@:expose("PeptideSide")
class PeptideSide {
    /** run a script; the text of what went wrong, or null */
    public static function run(source:String):String {
        var parser = new hscript.Parser();
        parser.allowTypes = true;
        parser.allowJSON = true;
        var interp = new PageInterp();
        interp.variables.set("Math", Math);
        interp.variables.set("Std", Std);
        interp.variables.set("Reflect", Reflect);
        interp.variables.set("StringTools", StringTools);
        try {
            interp.execute(parser.parseString(source));
            return null;
        } catch (e:Dynamic) {
            return Std.string(e);
        }
    }

    static function main() {}
}
