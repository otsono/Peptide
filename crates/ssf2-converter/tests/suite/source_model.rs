//! The source model reads a package whole: every class, with nothing the decompiler could not read
//! back, every frame script naming a method its class has, and every class bound to a symbol with a
//! timeline to run on. And what it reads is what the code says: each shape of the
//! language is stated here, with the statements it reads back as.
//! (the shapes other compilers make, which ours does not, are assembled in `src/model/tests.rs`.)

use ssf2_converter::model::{ast, ClassModel, MethodKind, SourceModel};
use test_content::{placed, rect, source, timeline, Clip, Parts};

const SHAPES: &str = r#"package kit {
	public class Shapes {
		public static const STEP:int = 3;
		public static var made:int = 0;
		public var list:Array = [];
		public var total:Number = 0;
		private var kept:Object = { deep: { n: 1 } };

		public function Shapes(arg0:int = 2, arg1:String = "x") {
			made++;
			total = arg0 * STEP;
		}

		public function get size():int { return list.length; }
		public function set size(arg0:int):void { list.length = arg0; }

		public function picks(arg0:*, arg1:*, arg2:*):* {
			return arg0 && (arg1 || arg2) ? (arg1 ? 1 : 2) : arg2 ? 3 : 4;
		}

		public function guards(arg0:*, arg1:*):* {
			if (!(arg0 && arg1) || arg0 === arg1) {
				return arg0 || { a: arg1 && 5 };
			}
			if (arg0 is String && !(arg1 in kept)) {
				return typeof arg0;
			}
			return (arg0 as Shapes) != null ? arg0.total : -arg1;
		}

		public function rounds(arg0:int):int {
			var sum:int = 0;
			for (var i:int = 0; i < arg0; i++) {
				if (i % 2 == 0) {
					continue;
				}
				var n:int = 0;
				while (true) {
					n++;
					if (n > i) {
						break;
					}
					if (n == 2) {
						continue;
					}
					sum += n;
				}
			}
			do {
				sum -= 1;
			} while (sum > 100);
			return sum;
		}

		public function choose(arg0:*):String {
			var said:String = "";
			switch (arg0) {
				case 1:
				case 2:
					said = "few";
					break;
				case "x":
					said = "letter";
				default:
					said += "!";
			}
			return said;
		}

		public function walks(arg0:Object, arg1:Array):Array {
			var out:Array = [];
			for (var key:String in arg0) {
				out.push(key + "=" + arg0[key]);
			}
			for each (var v:* in arg1) {
				if (v == null) {
					continue;
				}
				out[out.length] = v;
			}
			return out;
		}

		public function tries(arg0:Function):* {
			try {
				arg0(1);
			} catch (e:TypeError) {
				return e.message;
			} catch (e:*) {
				total = -1;
			}
			return null;
		}

		public function holds(arg0:int):Function {
			var count:int = arg0;
			return function(arg0:int):int {
				count += arg0;
				return count;
			};
		}

		public function writes(...rest):void {
			var i:int = rest.length;
			list[i] = i--;
			list[++i] = kept.deep.n++;
			kept.deep.n *= 2;
			delete kept.deep;
			kept["a" + i] = [i << 2, i >>> 1, ~i, i & 7 | 1, i ^ 2];
			if (rest[0] is Array) {
				throw new Error("no " + rest[0]);
			}
		}
	}
}
"#;

const MORE: &str = r#"package kit {
	public class More extends Shapes {
		override public function choose(arg0:*):String {
			return super.choose(arg0) + super.size + Shapes.STEP;
		}
		public function calls(arg0:Shapes):void {
			super.rounds(4);
			arg0.size = arg0.size + 1;
			Shapes.made = 0;
			arg0["walks"]({}, []);
		}
	}
}
"#;

fn package() -> Vec<u8> {
    let clip = |class: &str, n: usize, inner: Option<usize>| Clip { class: Some(class.into()), labels: [(0, "start".to_string()), (n - 1, "end".to_string())].into(),
        frames: (0..n).map(|f| match inner { Some(i) => vec![placed(1, i, f as f64, 0.0, "stance")], None => vec![rect(1, [0.0, 0.0, 10.0, 10.0], [1, 2, 3])] }).collect() };
    let parts = Parts { clips: vec![clip("kit_fla.Turn_1", 6, None), clip("Turn", 2, Some(0))], ..Parts::default() };
    test_content::package(parts, &[
        source("kit/Shapes", SHAPES), source("kit/More", MORE), timeline("Main", "", &[]), timeline("Turn", "", &[]),
        timeline("kit_fla.Turn_1", "\t\tpublic var n:int = 0;\n", &[(0, "n = 0;".into()), (2, "if (n++ < 3) {\n\tgotoAndPlay(\"start\");\n}".into()), (5, "stop();".into())]),
    ])
}

/// what of a package's code did not read whole
pub fn problems(model: &SourceModel) -> Vec<String> {
    let mut out = Vec::new();
    for c in model.classes.values() {
        out.extend(c.unreadable.iter().map(|u| format!("{}: unreadable: {u}", c.name)));
        out.extend(c.frame_scripts.iter().filter(|fs| !c.methods.iter().any(|m| m.name == fs.method)).map(|fs| format!("{} registers frame {} to {}, which it does not have", c.name, fs.frame, fs.method)));
        if !c.frame_scripts.is_empty() && c.symbol.is_some_and(|s| s != 0 && !model.sprites.contains_key(&s)) { out.push(format!("{} has frame scripts but its symbol is no sprite", c.name)) }
        // a value the decompiler kept to carry across a branch is folded back everywhere
        let mut joins = 0;
        for f in functions(c) { ast::walk_exprs(&f.body, &mut |e| if matches!(e, ast::Expr::Join { .. }) { joins += 1 }) }
        if joins > 0 { out.push(format!("{}: {joins} join slots left unfolded", c.name)) }
    }
    out
}

fn functions(c: &ClassModel) -> impl Iterator<Item = &ast::Function> { c.methods.iter().map(|m| &m.function).chain([&c.constructor, &c.static_init]) }

fn printed(model: &SourceModel, class: &str, method: &str) -> String {
    let m = model.classes[class].methods.iter().find(|m| m.name == method).unwrap_or_else(|| panic!("no {method}"));
    let mut out = String::new();
    ast::print_stmts(&mut out, &m.function.body, 0);
    out
}

#[test]
fn every_class_of_a_package_reads_whole() {
    let model = SourceModel::read(&package()).unwrap();
    assert_eq!(problems(&model), Vec::<String>::new());
    for class in ["Shapes", "More", "kit_fla.Turn_1", "Turn", "Main"] { assert!(model.classes.contains_key(class), "{class} among {:?}", model.classes.keys()) }
    let turn = &model.classes["kit_fla.Turn_1"];
    assert_eq!(turn.frame_scripts.iter().map(|f| (f.frame, f.method.as_str())).collect::<Vec<_>>(), [(0, "frame1"), (2, "frame3"), (5, "frame6")]);
    let sprite = &model.sprites[&turn.symbol.unwrap()];
    assert_eq!((sprite.frame_count, &sprite.labels[..]), (6, &[(0, "start".to_string()), (5, "end".to_string())][..]));
    assert_eq!(model.supers("More"), ["Shapes", "Object"]);
    // and whole fighters and stages, whose classes the game would run
    for (name, bytes) in [("hero", test_content::Fighter::hero().package()), ("rival", test_content::Fighter::rival().package()), ("plain", test_content::Stage::plain().package()), ("yard", test_content::Stage::yard().package())] {
        let model = SourceModel::read(&bytes).unwrap();
        assert_eq!(problems(&model), Vec::<String>::new(), "{name}");
        assert!(model.classes.contains_key("Main") && model.classes.values().any(|c| !c.frame_scripts.is_empty()), "{name}");
    }
}

/// each method as it reads back: registers for its parameters and locals (r1 is the first
/// parameter), `$t` for a value kept so it is worked out once and in its place
const READ: &[(&str, &str, &str)] = &[
    ("Shapes", "picks", r#"return (r1 && (r2 || r3)) ? (r2 ? 1 : 2) : (r3 ? 3 : 4);"#),
    ("Shapes", "guards", r#"if (!(r1 && r2) || (r1 === r2)) {
	return r1 || {"a": r2 && 5};
} else {
	if ((r1 is String) && !(r2 in this.kept)) {
		return typeof r1;
	} else {
		return !((r1 as Shapes) == null) ? r1.total : -r2;
	}
}"#),
    ("Shapes", "rounds", r#"r2 = 0;
r3 = 0;
r4 = 0;
r2 = 0;
r3 = 0;
while (r3 < r1) {
	if ((r3 % 2) != 0) {
		r4 = 0;
		while (true) {
			r4 = Int(Number(Number(r4)) + 1);
			if (r4 > r3) {
				break;
			} else {
				if (r4 != 2) {
					r2 = Int(r2 + r4);
				}
			}
		}
	}
	r3 = Int(Number(Number(r3)) + 1);
}
do {
	r2 = Int(r2 - 1);
} while (r2 > 100);
return r2;"#),
    ("Shapes", "choose", r#"r2 = null;
r2 = "";
r3 = r1;
if ((r3 === 1) || (r3 === 2)) {
	r2 = "few";
} else {
	if (r3 === "x") {
		r2 = "letter";
	}
	r2 = ((r2 + "!" : String) : String);
}
return r2;"#),
    ("Shapes", "walks", r#"r3 = null;
r4 = null;
r5 = undefined;
r3 = [];
r6 = r1;
r7 = 0;
while (hasnext2(r6, r7)) {
	r4 = (nextname(r6, r7) : String);
	r3.push((r4 + "=") + r1[r4]);
}
r7 = r2;
r6 = 0;
while (hasnext2(r7, r6)) {
	r5 = nextvalue(r7, r6);
	if (r5 != null) {
		r3[r3.length] = r5;
	}
}
return r3;"#),
    ("Shapes", "tries", r#"try {
	r1(1);
} catch (e: TypeError) {
	return caught0.message;
} catch (e: *) {
	this.total = -1;
}
return null;"#),
    ("Shapes", "holds", r#"arg0 = r1;
r3 = Int(arg0);
count = r3;
return function(arg0) {
	count = count + r1;
	return count;
};"#),
    ("Shapes", "writes", r#"r2 = 0;
r2 = Int(r1.length);
r3 = Number(r2);
$t1 = r2;
r2 = Int(Number(r3) - 1);
this.list[$t1] = r3;
r3 = Int(Number(r2) + 1);
r2 = Int(r3);
$t3 = this.kept.deep;
$t4 = Number($t3.n);
$t5 = r3;
r3 = $t4;
$t3.n = Number($t4) + 1;
this.list[$t5] = r3;
$t6 = this.kept.deep;
$t6.n = $t6.n * 2;
delete this.kept.deep;
this.kept["a" + r2] = [r2 << 2, r2 >>> 1, ~r2, (r2 & 7) | 1, r2 ^ 2];
if (r1[0] is Array) {
	throw new Error("no " + r1[0]);
} else {
	return;
}"#),
    ("More", "choose", r#"return (super.choose(r1) + super.size) + Shapes.STEP;"#),
    ("More", "calls", r#"super.rounds(4);
r1.size = r1.size + 1;
Shapes.made = 0;
r1["walks"]({}, []);
return;"#),
];

#[test]
fn every_shape_of_the_language_reads_back_as_what_it_does() {
    let model = SourceModel::read(&package()).unwrap();
    for (class, method, want) in READ { assert_eq!(printed(&model, class, method).trim_end(), *want, "{class}.{method}"); }
    let shapes = &model.classes["Shapes"];
    let field = |n: &str| { let f = shapes.fields.iter().find(|f| f.name == n).unwrap(); (f.is_static, f.is_const, f.type_name.as_deref()) };
    assert_eq!((field("STEP"), field("made"), field("kept")), ((true, true, Some("int")), (true, false, Some("int")), (false, false, Some("Object"))));
    let params: Vec<_> = shapes.constructor.params.iter().map(|p| (p.type_name.as_deref(), p.default.clone())).collect();
    assert_eq!(params, [(Some("int"), Some(ast::Expr::Int(2))), (Some("String"), Some(ast::Expr::Str("x".into())))]);
    let kinds: Vec<_> = shapes.methods.iter().filter(|m| m.name == "size").map(|m| m.kind).collect();
    assert_eq!(kinds, [MethodKind::Getter, MethodKind::Setter]);
    assert!(shapes.methods.iter().filter(|m| m.function.rest).map(|m| &m.name[..]).eq(["writes"]));
}
