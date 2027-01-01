//! A small skeleton written by hand whose poses can be worked out on paper.

// Every test file is a crate of its own and uses another part of this.
#![allow(dead_code)]

use rpixi_spine::SpineAtlas;

pub const ATLAS: &str = concat!(
    "page.png\n",
    "\tsize: 64, 64\n",
    "\tfilter: Linear, Linear\n",
    "quad\n",
    "\tbounds: 0, 0, 16, 16\n",
    "\n",
    "other.png\n",
    "\tsize: 32, 32\n",
    "\tfilter: Nearest, Nearest\n",
    "\tpma: true\n",
    "\trepeat: x\n",
    "second\n",
    "\tbounds: 0, 0, 16, 16\n",
);

pub const SKELETON: &str = r#"{
"skeleton": { "spine": "4.3.00" },
"bones": [
	{ "name": "root" },
	{ "name": "arm", "parent": "root", "x": 10, "y": 20, "rotation": 90 },
	{ "name": "hanging", "parent": "root", "x": 100, "y": 0 }
],
"slots": [
	{ "name": "arm", "bone": "arm", "attachment": "quad", "color": "ff800080" },
	{ "name": "clip", "bone": "root", "attachment": "clip" },
	{ "name": "clipped", "bone": "root", "attachment": "second", "blend": "additive", "dark": "204060" },
	{ "name": "hat", "bone": "root", "attachment": "hat", "blend": "screen" },
	{ "name": "box", "bone": "root", "attachment": "box" }
],
"constraints": [ { "type": "physics", "name": "hanging", "bone": "hanging", "x": 1, "y": 1, "gravity": 10 } ],
"skins": [
	{ "name": "default", "attachments": {
		"arm": { "quad": { "x": 4, "width": 16, "height": 8, "color": "80ffffff" } },
		"clip": { "clip": { "type": "clipping", "end": "clipped", "vertexCount": 4, "vertices": [ -4, -4, 4, -4, 4, 4, -4, 4 ] } },
		"clipped": { "second": { "width": 16, "height": 16 } },
		"box": { "box": { "type": "boundingbox", "vertexCount": 4, "vertices": [ 0, 0, 10, 0, 10, 10, 0, 10 ] } }
	} },
	{ "name": "small hat", "attachments": { "hat": { "hat": { "path": "quad", "y": 40, "width": 8, "height": 8 } } } },
	{ "name": "big hat", "attachments": { "hat": { "hat": { "path": "quad", "y": 40, "width": 80, "height": 8 } } } }
],
"events": { "step": { "int": 3, "float": 1.5, "string": "left", "audio": "step.wav", "volume": 0.5, "balance": -0.5 } },
"animations": {
	"swap": {
		"bones": { "arm": { "translate": [ {}, { "time": 1, "x": 10 } ] } },
		"drawOrder": [ { "offsets": [ { "slot": "arm", "offset": 2 } ] } ],
		"events": [ { "time": 0.5, "name": "step", "int": 7 } ]
	},
	"wave": { "bones": { "hanging": { "rotate": [ {}, { "time": 1, "value": 90 } ] } } }
}
}"#;

pub fn atlas() -> SpineAtlas {
    SpineAtlas::parse(ATLAS).expect("valid atlas")
}

/// Over one second the clipping outline moves one unit to the right. The draw order stays the same.
pub fn moving_clip() -> String {
    SKELETON
        .replace(
            r#""swap": {"#,
            r#""swap": { "attachments": { "default": { "clip": { "clip": { "deform": [
            {}, { "time": 1, "vertices": [ 1, 0, 1, 0, 1, 0, 1, 0 ] } ] } } } },"#,
        )
        .replace(r#""drawOrder""#, r#""unknown""#)
}
