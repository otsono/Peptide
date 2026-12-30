//! stages: the terrain, markers and boxes a stage's own clip holds, art either side of the fighters,
//! a camera background, and the classes of what lives there.

use crate::{flat, package, picture, placed, rect, source, timeline, Clip, Parts, Place, Source};
use std::collections::BTreeMap;

/// a box: left, top, right, bottom
pub type Edges = [f64; 4];

#[derive(Clone)]
pub struct Stage {
    pub id: String,
    pub solids: Vec<Edges>,
    pub soft: Vec<Edges>,
    pub starts: Vec<(f64, f64)>,
    pub spawns: Vec<(f64, f64)>,
    pub ledges: Vec<(f64, f64, &'static str)>,
    pub death: Edges,
    pub camera: Edges,
    /// art behind and before the fighters: size, colour, where
    pub background: Vec<(u32, u32, [u8; 3], f64, f64)>,
    pub foreground: Vec<(u32, u32, [u8; 3], f64, f64)>,
    /// clips the camera shows behind everything: linkage, and the `key: value, …` it is declared with besides
    pub camera_art: Vec<(String, String)>,
    /// how wide the first camera clip's picture is; each after it is half the one before
    pub wide: u32,
    /// how tall each is
    pub tall: u32,
    pub music: Vec<String>,
    /// members of the stage's class, as source
    pub members: String,
    /// clips linked by class: the class, its colour and box, the lines its frame runs
    pub clips: Vec<(String, [u8; 3], Edges, String)>,
    pub sources: Vec<Source>,
    /// more placed inside the background's clip
    pub scenery: Vec<(String, Edges, [u8; 3])>,
    /// the name a piece of it is placed under, by its class
    pub scenery_names: BTreeMap<String, String>,
    /// solid ground that is not a box: each its corners in order
    pub slopes: Vec<Vec<(f64, f64)>>,
    /// a clip whose box is the one around some corners is drawn as those corners
    pub cuts: Vec<Vec<(f64, f64)>>,
    /// clips named as they are given, each holding a box of its own and another clip with one (no name: one only placed)
    pub holders: Vec<(String, Edges, String, Edges)>,
    /// `clips` the ground holds: which, where, and the name it is there under
    pub placed: Vec<(String, f64, f64, String)>,
    /// how many frames the background's clip shows nothing for before its art
    pub late: usize,
    /// the ground's clips are linked under names that say nothing of what they are
    pub unnamed: bool,
    /// a class named in the code is read in one step (GETLEX) rather than found and then read
    pub getlex: bool,
    /// the pictures behind the fighters are placed as they are, not drawn on a shape
    pub bare: bool,
    /// the starts and respawns are placed under names of their own
    pub named: bool,
}

impl Stage {
    /// a plain stage: a floor, three soft platforms, everything a stage has to have, and no code of its own
    pub fn plain() -> Stage {
        Stage {
            id: "meadow".into(),
            solids: vec![[-261.5, 100.0, 261.5, 160.0]],
            soft: vec![[-180.0, 30.0, -80.0, 36.0], [80.0, 30.0, 180.0, 36.0], [-50.0, -40.0, 50.0, -34.0]],
            starts: vec![(-150.0, 100.0), (150.0, 100.0), (-60.0, 100.0), (60.0, 100.0)],
            spawns: vec![(-120.0, -100.0), (120.0, -100.0), (-40.0, -100.0), (40.0, -100.0)],
            ledges: vec![(-261.5, 100.0, "left"), (261.5, 100.0, "right")],
            death: [-600.0, -450.0, 600.0, 400.0], camera: [-420.0, -300.0, 420.0, 260.0],
            background: vec![(300, 120, [60, 110, 70], -150.0, 40.0), (60, 60, [150, 120, 60], 30.0, -20.0)],
            foreground: vec![], camera_art: vec![], wide: 640, tall: 300, music: vec!["bgm_meadow".into(), "bgm_night".into()],
            members: String::new(), clips: vec![], sources: vec![], scenery: vec![], scenery_names: BTreeMap::new(),
            slopes: vec![], cuts: vec![], holders: vec![], placed: vec![], late: 0, unnamed: false, getlex: false, bare: false, named: false,
        }
    }

    /// a stage with objects of its own: a faller that only comes with hazards on, a pool that is always
    /// there, a platform that slides, a camera background and art before the fighters
    pub fn yard() -> Stage {
        let mover = |class: &str, base: &str, linkage: &str, body: &str| source(class, format!(r#"package {{
	public class {class} extends {base} {{
		public function {class}(arg0:*) {{
			super(arg0);
		}}

		override public function getOwnStats():Object {{
			return {{ linkage_id: "{linkage}" }};
		}}
{body}
	}}
}}
"#));
        Stage {
            id: "yard".into(),
            foreground: vec![(80, 20, [40, 60, 40], -200.0, 90.0)],
            camera_art: vec![("yard_bg".into(), "xPanMultiplier: 0.5, yPanMultiplier: 0.4".into()), ("yard_far".into(), "xPanMultiplier: 0.02, yPanMultiplier: 0.02".into())],
            members: r#"
		private var ticks:int = 0;

		override public function initialize():void {
			if (SSF2API.isHazardsOn()) {
				SSF2API.spawnEnemy(Faller);
			}
			SSF2API.spawnEnemy(Pool);
			SSF2API.spawnPlatform(Slider);
		}

		override public function update():void {
			ticks++;
		}
"#.into(),
            clips: vec![
                ("yard_faller".into(), [90, 90, 110], [-20.0, -40.0, 20.0, 0.0], String::new()),
                ("yard_pool".into(), [220, 90, 20], [-60.0, 0.0, 60.0, 24.0], String::new()),
                ("yard_slider".into(), [150, 150, 40], [-40.0, 0.0, 40.0, 8.0], "type = \"platform\";\nclassAPI = Slider;".into()),
            ],
            sources: vec![
                mover("Faller", "SSF2Enemy", "yard_faller", r#"
		private var falling:Boolean = false;

		override public function initialize():void {
			setX(0);
			setY(-300);
		}

		override public function update():void {
			if (falling) {
				setY(getY() + 9);
				if (getY() > 60) {
					falling = false;
				}
			} else {
				setY(getY() - 2);
				if (getY() < -300) {
					falling = true;
				}
			}
		}"#),
                mover("Pool", "SSF2Enemy", "yard_pool", r#"
		override public function initialize():void {
			setX(-230);
			setY(180);
		}"#),
                mover("Slider", "SSF2Platform", "yard_slider", r#"
		private var right:Boolean = true;

		override public function initialize():void {
			setX(-100);
			setY(-120);
		}

		override public function update():void {
			setX(getX() + (right ? 2 : -2));
			if (getX() > 100) {
				right = false;
			} else if (getX() < -100) {
				right = true;
			}
		}"#),
            ],
            ..Stage::plain()
        }
    }

    pub fn edit(mut self, change: impl FnOnce(&mut Stage)) -> Stage { change(&mut self); self }

    /// the stage's class
    pub fn class(&self) -> String { format!("{}{}Stage", self.id[..1].to_uppercase(), &self.id[1..]) }

    pub fn package(&self) -> Vec<u8> {
        let id = &self.id;
        let (mut parts, mut sources) = (Parts::default(), self.sources.clone());
        let grey = [120, 120, 120];
        // (what a piece of a stage is, its clip says as it is shown)
        let mut piece = |parts: &mut Parts, class: &str, kind: &str, at: Edges| -> usize {
            parts.clips.push(Clip { class: Some(class.into()), frames: vec![vec![rect(1, at, grey)]], labels: BTreeMap::new() });
            sources.push(marker(class, &format!("type = \"{kind}\";\nthis.visible = false;")));
            parts.clips.len() - 1
        };
        let clip = |parts: &mut Parts, class: Option<String>, frame: Vec<Place>| { parts.clips.push(Clip { class, frames: vec![frame], labels: BTreeMap::new() }); parts.clips.len() - 1 };
        let mut holders: Vec<Source> = vec![];
        let (ground, deck) = if self.unnamed { ("slab", "shelf") } else { ("terrain", "platform") };
        let mut terrain: Vec<Place> = vec![];
        let put = |terrain: &mut Vec<Place>, c: usize, x: f64, y: f64| terrain.push(placed(terrain.len() as u16 + 1, c, x, y, ""));
        for (i, r) in self.solids.iter().enumerate() { let c = piece(&mut parts, &format!("{id}_{ground}{i}"), "terrain", *r); put(&mut terrain, c, 0.0, 0.0); }
        for (i, r) in self.soft.iter().enumerate() { let c = piece(&mut parts, &format!("{id}_{deck}{i}"), "platform", *r); put(&mut terrain, c, 0.0, 0.0); }
        for (i, corners) in self.slopes.iter().enumerate() { let c = piece(&mut parts, &format!("{id}_{ground}_slope{i}"), "terrain", bounds(corners)); put(&mut terrain, c, 0.0, 0.0); }
        for (outer, at, inner, held) in &self.holders {
            clip(&mut parts, (!inner.is_empty()).then(|| inner.clone()), vec![rect(1, *held, grey)]);
            let held = parts.clips.len() - 1;
            let c = clip(&mut parts, Some(outer.clone()), vec![rect(1, *at, grey), placed(2, held, 0.0, 0.0, "")]);
            holders.extend([outer, inner].into_iter().filter(|n| !n.is_empty()).map(|n| timeline(n, "", &[])));
            put(&mut terrain, c, 0.0, 0.0);
        }
        for (class, x, y, name) in &self.placed {
            let (_, rgb, at, _) = self.clips.iter().find(|c| c.0 == *class).expect("a placed clip is one of `clips`");
            let c = clip(&mut parts, Some(class.clone()), vec![rect(1, *at, *rgb)]);
            terrain.push(placed(terrain.len() as u16 + 1, c, *x, *y, name));
        }
        let dot = [-4.0, -4.0, 4.0, 4.0];
        for (x, y, side) in &self.ledges { let c = piece(&mut parts, &format!("{id}_ledge_mc_{side}"), &format!("{}_ledge", &side[..1]), dot); put(&mut terrain, c, *x, *y); }
        for (list, what) in [(&self.starts, "Start"), (&self.spawns, "Spawn")] {
            for (i, (x, y)) in list.iter().enumerate() {
                let c = piece(&mut parts, &format!("{id}_fla.p{}_{what}_{}", i + 1, i + 9), &format!("p{}_{}", i + 1, what.to_lowercase()), dot);
                terrain.push(placed(terrain.len() as u16 + 1, c, *x, *y, &if self.named { format!("{}{i}", what.to_lowercase()) } else { String::new() }));
            }
        }
        let edge = piece(&mut parts, &format!("{id}_boundary"), "boundary", [0.0, 0.0, 100.0, 100.0]);
        for (b, name) in [(self.death, "deathBoundary"), (self.camera, "camBoundary")] {
            let mut p = placed(terrain.len() as u16 + 1, edge, b[0], b[1], name);
            (p.matrix[0], p.matrix[3]) = ((b[2] - b[0]) / 100.0, (b[3] - b[1]) / 100.0);
            terrain.push(p);
        }
        let ground = clip(&mut parts, None, terrain);
        sources.extend(holders);
        let art = |parts: &mut Parts, side: &str, all: &[(u32, u32, [u8; 3], f64, f64)]| -> Vec<Place> {
            all.iter().enumerate().map(|(i, (w, h, rgb, x, y))| {
                let key = format!("{id}_{side}{i}");
                parts.pictures.insert(key.clone(), flat(*w, *h, *rgb));
                picture(i as u16 + 1, &key, *x, *y)
            }).collect()
        };
        let mut behind = art(&mut parts, "back", &self.background);
        let before = art(&mut parts, "front", &self.foreground);
        for (class, at, rgb) in &self.scenery {
            parts.clips.push(Clip { class: Some(class.clone()), frames: vec![vec![rect(1, *at, *rgb)]], labels: BTreeMap::new() });
            sources.push(timeline(class, "", &[]));
            behind.push(placed(behind.len() as u16 + 1, parts.clips.len() - 1, 0.0, 0.0, self.scenery_names.get(class).map_or("", |n| n)));
        }
        let (back, front) = (clip(&mut parts, None, behind), clip(&mut parts, None, before));
        for _ in 0..self.late { parts.clips[back].frames.insert(0, vec![]); }
        let mut all = vec![placed(1, back, 0.0, 0.0, "background"), placed(2, ground, 0.0, 0.0, "terrain")];
        if !self.foreground.is_empty() { all.push(placed(3, front, 0.0, 0.0, "foreground")); }
        let whole = clip(&mut parts, Some(format!("stage_{id}")), all);
        sources.push(timeline(&format!("stage_{id}"), "", &[]));
        let (cx, cy) = (275.0, 200.0);
        for (i, (class, _)) in self.camera_art.iter().enumerate() {
            let key = format!("{class}_art");
            parts.pictures.insert(key.clone(), flat(self.wide >> i, self.tall, [120, 170 - 40 * i as u8, 220]));
            let c = clip(&mut parts, Some(class.clone()), vec![picture(1, &key, -320.0, -200.0)]);
            sources.push(timeline(class, "", &[]));
            parts.root.push(placed(i as u16 + 1, c, cx, cy, ""));
        }
        parts.root.push(placed(20, whole, cx, cy, "stageMC"));
        for (class, rgb, at, body) in &self.clips {
            if !self.placed.iter().any(|p| p.0 == *class) { clip(&mut parts, Some(class.clone()), vec![rect(1, *at, *rgb)]); }
            sources.push(marker(class, body));
        }
        let class = self.class();
        sources.push(source(&class, format!("package {{\n\tpublic class {class} extends SSF2Stage {{\n{}\n\t\tpublic function {class}(arg0:*) {{\n\t\t\tsuper(arg0);\n\t\t}}\n\t}}\n}}\n", self.members)));
        let linked = parts.clips.iter().filter_map(|c| c.class.as_ref()).map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
        let music = self.music.iter().map(|m| format!("{{ id: \"{m}\" }}")).collect::<Vec<_>>().join(", ");
        let backs = self.camera_art.iter().map(|(c, more)| format!("{{ linkage_id: \"{c}\"{}{more} }}", if more.is_empty() { "" } else { ", " })).collect::<Vec<_>>().join(", ");
        sources.push(source("Main", format!(r#"package {{
	public dynamic class Main extends SSF2Asset {{
		public var stageMC:stage_{id};

		public function Main() {{
			super();
			addFrameScript(1, frame2);
			register("id", "{id}");
			register("guid", "{guid}");
			register("resources", {{ movieclips: [{linked}], sounds: [] }});
			register("music", [{music}]);
			register("stage", {class});
			register("camera", {{ x_start: {cx}, y_start: {cy}, backgrounds: [{backs}] }});
		}}

		internal function frame2():* {{
			stop();
		}}
	}}
}}
"#, guid = ssf2_converter::uuid_gen::det_uuid(&format!("test-content::{id}")))));
        let shapes = [&self.slopes[..], &self.cuts].concat();
        if shapes.is_empty() && !self.getlex && !self.bare { return package(parts, &sources) }
        let mut movie = crate::swf(parts, &sources);
        if !shapes.is_empty() { movie = redrawn(&movie, &shapes); }
        if self.bare { movie = bared(&movie, &self.background); }
        if self.getlex { one_step(&mut movie); }
        ssf2_converter::package_build::container(&movie)
    }
}

/// the box around some corners
fn bounds(corners: &[(f64, f64)]) -> Edges {
    corners.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, (x, y)| [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)])
}

/// a movie with the box drawn around each of `shapes` drawn as the shape itself
fn redrawn(movie: &[u8], shapes: &[Vec<(f64, f64)>]) -> Vec<u8> {
    use swf::{Point, PointDelta, ShapeRecord, Tag, Twips};
    let buf = swf::decompress_swf(movie).expect("a movie");
    let mut read = swf::parse_swf(&buf).expect("a movie");
    for corners in shapes {
        let b = bounds(corners).map(Twips::from_pixels);
        let shape = read.tags.iter_mut().find_map(|t| match t {
            Tag::DefineShape(s) if [s.shape_bounds.x_min, s.shape_bounds.y_min, s.shape_bounds.x_max, s.shape_bounds.y_max] == b => Some(s),
            _ => None,
        }).expect("the box drawn for the shape");
        let ShapeRecord::StyleChange(start) = &mut shape.shape[0] else { panic!("a shape starts with its fill") };
        let at: Vec<Point<Twips>> = corners.iter().map(|(x, y)| Point::new(Twips::from_pixels(*x), Twips::from_pixels(*y))).collect();
        start.move_to = Some(at[0]);
        shape.shape.truncate(1);
        shape.shape.extend((0..at.len()).map(|i| {
            let (p, q) = (at[i], at[(i + 1) % at.len()]);
            ShapeRecord::StraightEdge { delta: PointDelta::new(q.x - p.x, q.y - p.y) }
        }));
    }
    let mut out = Vec::new();
    swf::write_swf(read.header.swf_header(), &read.tags, &mut out).expect("the movie is written");
    out
}

/// a movie with each of `pictures` placed itself where the shape it is drawn on was
fn bared(movie: &[u8], pictures: &[(u32, u32, [u8; 3], f64, f64)]) -> Vec<u8> {
    use swf::{FillStyle, PlaceObjectAction, Tag, Twips};
    let buf = swf::decompress_swf(movie).expect("a movie");
    let mut read = swf::parse_swf(&buf).expect("a movie");
    let drawn: BTreeMap<u16, u16> = read.tags.iter().filter_map(|t| match t {
        Tag::DefineShape(s) if pictures.iter().any(|p| (s.shape_bounds.width(), s.shape_bounds.height()) == (Twips::from_pixels(p.0 as f64), Twips::from_pixels(p.1 as f64))) =>
            s.styles.fill_styles.iter().find_map(|f| if let FillStyle::Bitmap { id, .. } = f { Some((s.id, *id)) } else { None }),
        _ => None,
    }).collect();
    assert_eq!(drawn.len(), pictures.len(), "a shape for each picture");
    for t in &mut read.tags {
        let Tag::DefineSprite(s) = t else { continue };
        for t in &mut s.tags {
            let Tag::PlaceObject(p) = t else { continue };
            if let PlaceObjectAction::Place(id) = &mut p.action { if let Some(b) = drawn.get(id) { (*id, p.has_image) = (*b, true); } }
        }
    }
    let mut out = Vec::new();
    swf::write_swf(read.header.swf_header(), &read.tags, &mut out).expect("the movie is written");
    out
}

/// every name its code finds and then reads, read in one step instead (the rest of the room left as NOPs)
fn one_step(movie: &mut [u8]) {
    let (nop, find, getlex, get) = (0x02u8, 0x5du8, 0x60u8, 0x66u8);
    let bodies: Vec<Vec<u8>> = ssf2_converter::swf_parser::parse(movie).expect("a movie").abc_blocks.iter()
        .flat_map(|b| ssf2_converter::abc_parser::parse(b).expect("its code").method_bodies).map(|b| b.bytecode.to_vec()).collect();
    for body in bodies {
        let Some(at) = movie.windows(body.len().max(1)).position(|w| w == body) else { continue };
        let code = &mut movie[at..at + body.len()];
        for i in 0..code.len() {
            let Some(n) = (code[i] == find).then(|| 1 + code[i + 1..].iter().position(|b| b & 0x80 == 0).unwrap_or(0)) else { continue };
            let next = i + 1 + n;
            if next + n < code.len() && code[next] == get && code[i + 1..next] == code[next + 1..next + 1 + n] {
                code[i] = getlex;
                code[next..next + 1 + n].fill(nop);
            }
        }
    }
}

/// a clip that says what it is as it is shown
fn marker(class: &str, body: &str) -> Source {
    timeline(class, "\t\tpublic var type:String;\n\t\tpublic var classAPI:Class;\n", &if body.is_empty() { vec![] } else { vec![(0, body.to_string())] })
}
