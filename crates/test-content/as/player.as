// the player's own classes, as much of them as the tests' code uses, over the test machine (src/avm).
// a file per class, split at each line of dashes
package { public dynamic class Error { public var message:String; public var name:String = "Error"; private var _id:int; public function Error(message:* = "", id:* = 0) { this.message = String(message); _id = id; } public function get errorID():int { return _id; } public function getStackTrace():String { return null; } } }
----
package { public dynamic class TypeError extends Error { public function TypeError(message:* = "", id:* = 0) { super(message, id); name = "TypeError"; } } }
----
package { public dynamic class ReferenceError extends Error { public function ReferenceError(message:* = "", id:* = 0) { super(message, id); name = "ReferenceError"; } } }
----
package { public dynamic class RangeError extends Error { public function RangeError(message:* = "", id:* = 0) { super(message, id); name = "RangeError"; } } }
----
package { public dynamic class ArgumentError extends Error { public function ArgumentError(message:* = "", id:* = 0) { super(message, id); name = "ArgumentError"; } } }
----
package { public dynamic class VerifyError extends Error { public function VerifyError(message:* = "", id:* = 0) { super(message, id); name = "VerifyError"; } } }
----
package { public dynamic class SyntaxError extends Error { public function SyntaxError(message:* = "", id:* = 0) { super(message, id); name = "SyntaxError"; } } }
----
package flash.errors { public dynamic class StackOverflowError extends Error { public function StackOverflowError(message:* = "", id:* = 0) { super(message, id); name = "Error"; } } }
----
package flash.geom {
	public class Point {
		public var x:Number; public var y:Number;
		public function Point(x:Number = 0, y:Number = 0) { this.x = x; this.y = y; }
		public function get length():Number { return Math.sqrt(x * x + y * y); }
		public function add(v:Point):Point { return new Point(x + v.x, y + v.y); }
		public function subtract(v:Point):Point { return new Point(x - v.x, y - v.y); }
		public function clone():Point { return new Point(x, y); }
		public function equals(v:Point):Boolean { return x == v.x && y == v.y; }
		public function toString():String { return "(x=" + x + ", y=" + y + ")"; }
		public static function distance(a:Point, b:Point):Number { return a.subtract(b).length; }
	}
}
----
package flash.geom {
	public class Matrix {
		public var a:Number; public var b:Number; public var c:Number; public var d:Number; public var tx:Number; public var ty:Number;
		public function Matrix(a:Number = 1, b:Number = 0, c:Number = 0, d:Number = 1, tx:Number = 0, ty:Number = 0) { this.a = a; this.b = b; this.c = c; this.d = d; this.tx = tx; this.ty = ty; }
		public function clone():Matrix { return new Matrix(a, b, c, d, tx, ty); }
		public function identity():void { a = 1; b = 0; c = 0; d = 1; tx = 0; ty = 0; }
		public function translate(dx:Number, dy:Number):void { tx += dx; ty += dy; }
		public function scale(sx:Number, sy:Number):void { a *= sx; c *= sx; tx *= sx; b *= sy; d *= sy; ty *= sy; }
		public function rotate(angle:Number):void { var s:Number = Math.sin(angle); concat(new Matrix(Math.cos(angle), s, -s, Math.cos(angle))); }
		public function concat(m:Matrix):void {
			var na:Number = a * m.a + b * m.c; b = a * m.b + b * m.d; a = na;
			var nc:Number = c * m.a + d * m.c; d = c * m.b + d * m.d; c = nc;
			var nx:Number = tx * m.a + ty * m.c + m.tx; ty = tx * m.b + ty * m.d + m.ty; tx = nx;
		}
		public function invert():void {
			var det:Number = a * d - b * c; if (det == 0) { a = 0; b = 0; c = 0; d = 0; tx = -tx; ty = -ty; return; }
			var na:Number = d / det; var nb:Number = -b / det; var nc:Number = -c / det; var nd:Number = a / det;
			var nx:Number = -(na * tx + nc * ty); ty = -(nb * tx + nd * ty); tx = nx; a = na; b = nb; c = nc; d = nd;
		}
		public function transformPoint(p:Point):Point { return new Point(a * p.x + c * p.y + tx, b * p.x + d * p.y + ty); }
		public function deltaTransformPoint(p:Point):Point { return new Point(a * p.x + c * p.y, b * p.x + d * p.y); }
		public function toString():String { return "(a=" + a + ", b=" + b + ", c=" + c + ", d=" + d + ", tx=" + tx + ", ty=" + ty + ")"; }
	}
}
----
package flash.geom {
	public class Rectangle {
		public var x:Number; public var y:Number; public var width:Number; public var height:Number;
		public function Rectangle(x:Number = 0, y:Number = 0, width:Number = 0, height:Number = 0) { this.x = x; this.y = y; this.width = width; this.height = height; }
		public function get left():Number { return x; }
		public function get top():Number { return y; }
		public function get right():Number { return x + width; }
		public function get bottom():Number { return y + height; }
		public function isEmpty():Boolean { return width <= 0 || height <= 0; }
		public function clone():Rectangle { return new Rectangle(x, y, width, height); }
		public function contains(px:Number, py:Number):Boolean { return px >= x && px < right && py >= y && py < bottom; }
		public function intersects(r:Rectangle):Boolean { return !intersection(r).isEmpty(); }
		public function intersection(r:Rectangle):Rectangle {
			var l:Number = Math.max(x, r.x); var t:Number = Math.max(y, r.y); var w:Number = Math.min(right, r.right) - l; var h:Number = Math.min(bottom, r.bottom) - t;
			return isEmpty() || r.isEmpty() || w <= 0 || h <= 0 ? new Rectangle() : new Rectangle(l, t, w, h);
		}
		public function union(r:Rectangle):Rectangle {
			if (isEmpty()) { return r.clone(); } if (r.isEmpty()) { return clone(); }
			var l:Number = Math.min(x, r.x); var t:Number = Math.min(y, r.y); return new Rectangle(l, t, Math.max(right, r.right) - l, Math.max(bottom, r.bottom) - t);
		}
		public function toString():String { return "(x=" + x + ", y=" + y + ", w=" + width + ", h=" + height + ")"; }
	}
}
----
package flash.geom {
	public class ColorTransform {
		public var redMultiplier:Number; public var greenMultiplier:Number; public var blueMultiplier:Number; public var alphaMultiplier:Number;
		public var redOffset:Number; public var greenOffset:Number; public var blueOffset:Number; public var alphaOffset:Number;
		public function ColorTransform(r:Number = 1, g:Number = 1, b:Number = 1, a:Number = 1, ro:Number = 0, go:Number = 0, bo:Number = 0, ao:Number = 0) {
			redMultiplier = r; greenMultiplier = g; blueMultiplier = b; alphaMultiplier = a; redOffset = ro; greenOffset = go; blueOffset = bo; alphaOffset = ao;
		}
		public function get color():uint { return (redOffset << 16) | (greenOffset << 8) | blueOffset; }
		public function set color(v:uint):void { redMultiplier = 0; greenMultiplier = 0; blueMultiplier = 0; redOffset = (v >> 16) & 255; greenOffset = (v >> 8) & 255; blueOffset = v & 255; }
	}
}
----
package flash.events {
	public class Event {
		public static const ENTER_FRAME:String = "enterFrame"; public static const ADDED_TO_STAGE:String = "addedToStage"; public static const REMOVED_FROM_STAGE:String = "removedFromStage"; public static const COMPLETE:String = "complete";
		private var _type:String; public function Event(type:String, bubbles:Boolean = false, cancelable:Boolean = false) { _type = type; }
		public function get type():String { return _type; }
	}
}
----
package flash.events {
	public class EventDispatcher {
		private var _heard:Object = {};
		public function EventDispatcher(target:* = null) {}
		public function addEventListener(type:String, f:Function, capture:Boolean = false, priority:int = 0, weak:Boolean = false):void { if (_heard[type] == null) { _heard[type] = []; } if (_heard[type].indexOf(f) < 0) { _heard[type].push(f); } }
		public function removeEventListener(type:String, f:Function, capture:Boolean = false):void { if (_heard[type] != null && _heard[type].indexOf(f) >= 0) { _heard[type].splice(_heard[type].indexOf(f), 1); } }
		public function hasEventListener(type:String):Boolean { return _heard[type] != null && _heard[type].length > 0; }
		public function dispatchEvent(e:Event):Boolean { if (_heard[e.type] != null) { for each (var f:Function in _heard[e.type].concat()) { f(e); } } return true; }
	}
}
----
package flash.filters { public class BitmapFilter { public function BitmapFilter() {} } }
----
package flash.filters {
	public class GlowFilter extends BitmapFilter {
		public var color:uint; public var alpha:Number; public var blurX:Number; public var blurY:Number; public var strength:Number; public var quality:int; public var inner:Boolean; public var knockout:Boolean;
		public function GlowFilter(color:int = 0xFF0000, alpha:Number = 1, blurX:Number = 6, blurY:Number = 6, strength:Number = 2, quality:int = 1, inner:Boolean = false, knockout:Boolean = false) {
			super(); this.color = color; this.alpha = alpha; this.blurX = blurX; this.blurY = blurY; this.strength = strength; this.quality = quality; this.inner = inner; this.knockout = knockout;
		}
	}
}
----
package flash.filters {
	public class ColorMatrixFilter extends BitmapFilter {
		public var matrix:Array; public function ColorMatrixFilter(matrix:Array = null) { super(); this.matrix = matrix != null ? matrix : [1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0]; }
	}
}
----
package flash.display {
	public class BlendMode {
		public static const ADD:String = "add"; public static const ALPHA:String = "alpha"; public static const DIFFERENCE:String = "difference"; public static const ERASE:String = "erase"; public static const LAYER:String = "layer"; public static const LIGHTEN:String = "lighten";
		public static const MULTIPLY:String = "multiply"; public static const NORMAL:String = "normal"; public static const OVERLAY:String = "overlay"; public static const SCREEN:String = "screen"; public static const SUBTRACT:String = "subtract";
	}
}
----
package flash.display {
	import flash.geom.*; import flash.filters.*;
	public class BitmapData {
		private var _w:int; private var _h:int; private var _clear:Boolean; private var _p:Vector.<uint>;
		public function BitmapData(width:int, height:int, transparent:Boolean = true, color:Number = 0xFFFFFFFF) {
			if (width <= 0 || height <= 0) { throw new ArgumentError("Error #2015", 2015); }
			_w = width; _h = height; _clear = transparent; _p = new Vector.<uint>(width * height); fillRect(rect, color);
		}
		public function get width():int { return _w; }
		public function get height():int { return _h; }
		public function get transparent():Boolean { return _clear; }
		public function get rect():Rectangle { return new Rectangle(0, 0, _w, _h); }
		private function inside(x:int, y:int):Boolean { return x >= 0 && y >= 0 && x < _w && y < _h; }
		public function getPixel32(x:int, y:int):uint { return inside(x, y) ? _p[y * _w + x] : 0; }
		public function getPixel(x:int, y:int):uint { return getPixel32(x, y) & 0xFFFFFF; }
		public function setPixel32(x:int, y:int, color:uint):void { if (inside(x, y)) { _p[y * _w + x] = _clear ? color : color | 0xFF000000; } }
		public function fillRect(r:Rectangle, color:uint):void { if (!_clear) { color = color | 0xFF000000; } if (color == 0 && r.width == _w && r.height == _h) { _p = new Vector.<uint>(_w * _h); return; } for (var y:int = r.top; y < r.bottom; y++) { for (var x:int = r.left; x < r.right; x++) { setPixel32(x, y, color); } } }
		public function draw(source:BitmapData, matrix:Matrix = null, turn:ColorTransform = null, blendMode:String = null, clip:Rectangle = null, smoothing:Boolean = false):void {
			if (blendMode != null && blendMode != "normal") { throw new ArgumentError("a picture drawn as " + blendMode + " is not known to the test machine"); }
			var m:Matrix = matrix == null ? new Matrix() : matrix; var r:Rectangle = clip == null ? rect : clip;
			__native("draw", _p, _w, source._p, source._w, [m.a, m.b, m.c, m.d, m.tx, m.ty], [r.left, r.top, r.right, r.bottom], turn == null ? null : [turn.redMultiplier, turn.greenMultiplier, turn.blueMultiplier, turn.alphaMultiplier, turn.redOffset, turn.greenOffset, turn.blueOffset, turn.alphaOffset]);
		}
		public function applyFilter(source:BitmapData, from:Rectangle, at:Point, filter:BitmapFilter):void {
			if (source != this || !(filter is ColorMatrixFilter) || from.width != _w || from.height != _h || at.x != 0 || at.y != 0) { throw new ArgumentError("a filter of a part of a picture, or one that is no colour matrix, is not known to the test machine"); }
			__native("mix", _p, ColorMatrixFilter(filter).matrix);
		}
		public function clone():BitmapData { var b:BitmapData = new BitmapData(_w, _h, _clear, 0); b._p = _p.concat(); return b; }
		public function dispose():void { _w = 0; _h = 0; _p = new Vector.<uint>(); }
	}
}
----
package flash.geom {
	import flash.display.DisplayObject;
	public class Transform {
		private var _of:*; private var _color:ColorTransform = new ColorTransform();
		public function Transform(of:*) { _of = of; }
		public function get matrix():Matrix { return _of.__matrix(); }
		public function set matrix(m:Matrix):void { _of.__place(m); }
		public function get colorTransform():ColorTransform { return _color; }
		public function set colorTransform(c:ColorTransform):void { _color = c; _of.alpha = c.alphaMultiplier; }
	}
}
----
package flash.display {
	import flash.events.EventDispatcher; import flash.geom.*;
	public class DisplayObject extends EventDispatcher {
		private var _x:Number = 0; private var _y:Number = 0; private var _sx:Number = 1; private var _sy:Number = 1; private var _turn:Number = 0; private var _lean:Number = 0; private var _alpha:Number = 1; private var _filters:Array = [];
		public var name:String = ""; public var visible:Boolean = true; public var blendMode:String = "normal"; public var mask:* = null; private var _transform:Transform; private var _parent:* = null;
		public function DisplayObject() { super(); }
		public function get parent():* { return _parent; }
		public function __under(p:*):void { _parent = p; }
		public function get x():Number { return _x; }
		public function set x(v:Number):void { _x = isNaN(v) ? 0 : v; }
		public function get y():Number { return _y; }
		public function set y(v:Number):void { _y = isNaN(v) ? 0 : v; }
		public function get scaleX():Number { return _sx; }
		public function set scaleX(v:Number):void { _sx = v; }
		public function get scaleY():Number { return _sy; }
		public function set scaleY(v:Number):void { _sy = v; }
		public function get rotation():Number { return _turn; }
		public function set rotation(v:Number):void { v = v % 360; _turn = v > 180 ? v - 360 : v < -180 ? v + 360 : v; }
		public function get alpha():Number { return _alpha; }
		public function set alpha(v:Number):void { _alpha = int(v * 256) / 256; }      // (kept in 256ths)
		public function get filters():Array { return _filters.concat(); }
		public function set filters(v:Array):void { _filters = v == null ? [] : v.concat(); }
		public function get transform():Transform { if (_transform == null) { _transform = new Transform(this); } return _transform; }
		public function __matrix():Matrix { var r:Number = _turn * Math.PI / 180; var q:Number = r + _lean; return new Matrix(Math.cos(r) * _sx, Math.sin(r) * _sx, -Math.sin(q) * _sy, Math.cos(q) * _sy, _x, _y); }
		public function __place(m:Matrix):void { var r:Number = Math.atan2(m.b, m.a); _turn = r * 180 / Math.PI; _lean = Math.atan2(-m.c, m.d) - r; _sx = Math.sqrt(m.a * m.a + m.b * m.b); _sy = Math.sqrt(m.c * m.c + m.d * m.d); _x = m.tx; _y = m.ty; }
		public function __whole():Matrix { var m:Matrix = __matrix(); for (var p:* = _parent; p != null; p = p.parent) { m.concat(p.__matrix()); } return m; }
		// what it takes up, seen through a matrix
		public function __span(m:Matrix):Rectangle { return new Rectangle(); }
		protected function seen(r:Rectangle, m:Matrix):Rectangle {
			if (r.width == 0 && r.height == 0) { return new Rectangle(); }
			var l:Number = Number.MAX_VALUE; var t:Number = Number.MAX_VALUE; var e:Number = -Number.MAX_VALUE; var b:Number = -Number.MAX_VALUE;
			for each (var p:Point in [new Point(r.left, r.top), new Point(r.right, r.top), new Point(r.left, r.bottom), new Point(r.right, r.bottom)]) { p = m.transformPoint(p); l = Math.min(l, p.x); t = Math.min(t, p.y); e = Math.max(e, p.x); b = Math.max(b, p.y); }
			return new Rectangle(l, t, e - l, b - t);
		}
		public function getBounds(of:*):Rectangle { if (of == this) { return __span(new Matrix()); } var m:Matrix = __whole(); if (of != null) { var back:Matrix = of.__whole(); back.invert(); m.concat(back); } return __span(m); }
		public function getRect(of:*):Rectangle { return getBounds(of); }
		public function get width():Number { return __span(__matrix()).width; }
		public function set width(v:Number):void { var now:Number = __span(new Matrix()).width; if (now != 0) { _sx = v / now; } }
		public function get height():Number { return __span(__matrix()).height; }
		public function set height(v:Number):void { var now:Number = __span(new Matrix()).height; if (now != 0) { _sy = v / now; } }
		public function localToGlobal(p:Point):Point { return __whole().transformPoint(p); }
		public function globalToLocal(p:Point):Point { var m:Matrix = __whole(); m.invert(); return m.transformPoint(p); }
	}
}
----
package flash.display {
	import flash.geom.*;
	public class Graphics {
		private var _span:Rectangle = new Rectangle(); private var _fills:Boolean = false; private var _px:Number = 0; private var _py:Number = 0;
		public function Graphics() {}
		public function __span():Rectangle { return _span; }
		private function takes(l:Number, t:Number, r:Number, b:Number):void { if (_fills) { _span = _span.union(new Rectangle(l, t, r - l, b - t)); } }
		public function clear():void { _span = new Rectangle(); _fills = false; }
		public function beginFill(color:uint, alpha:Number = 1):void { _fills = true; }
		public function beginBitmapFill(b:BitmapData, m:Matrix = null, repeat:Boolean = true, smooth:Boolean = false):void { _fills = true; }
		public function endFill():void { _fills = false; }
		public function drawRect(x:Number, y:Number, w:Number, h:Number):void { takes(x, y, x + w, y + h); }
		public function drawCircle(x:Number, y:Number, r:Number):void { takes(x - r, y - r, x + r, y + r); }
		public function drawTriangles(places:Vector.<Number>, corners:Vector.<int> = null, sheet:Vector.<Number> = null, culling:String = "none"):void {
			if (corners != null && corners.length % 3 != 0) { throw new ArgumentError("Error #2004", 2004); }
			if (places.length > 0) { var s:Array = __native("span", places); takes(s[0], s[1], s[2], s[3]); }
		}
	}
}
----
package flash.display {
	import flash.geom.*;
	public class Shape extends DisplayObject {
		private var _drawn:Graphics = new Graphics(); public function Shape() { super(); }
		public function get graphics():Graphics { return _drawn; }
		override public function __span(m:Matrix):Rectangle { return seen(_drawn.__span(), m); }
	}
}
----
package flash.display {
	import flash.geom.*;
	public class Bitmap extends DisplayObject {
		public var bitmapData:BitmapData; public var pixelSnapping:String; public var smoothing:Boolean;
		public function Bitmap(bitmapData:BitmapData = null, pixelSnapping:String = "auto", smoothing:Boolean = false) { super(); this.bitmapData = bitmapData; this.pixelSnapping = pixelSnapping; this.smoothing = smoothing; }
		override public function __span(m:Matrix):Rectangle { return bitmapData == null ? new Rectangle() : seen(bitmapData.rect, m); }
	}
}
----
package flash.display { public class InteractiveObject extends DisplayObject { public var mouseEnabled:Boolean = true; public function InteractiveObject() { super(); } } }
----
package flash.display {
	import flash.geom.*;
	public class DisplayObjectContainer extends InteractiveObject {
		private var _held:Array = []; public var mouseChildren:Boolean = true; public function DisplayObjectContainer() { super(); }
		public function get numChildren():int { return _held.length; }
		public function addChild(c:DisplayObject):DisplayObject { return addChildAt(c, c != null && c.parent == this ? _held.length - 1 : _held.length); }
		public function addChildAt(c:DisplayObject, at:int):DisplayObject {
			if (c == null) { throw new TypeError("Error #2007", 2007); } if (c == this) { throw new ArgumentError("Error #2024", 2024); }
			if (c.parent != null) { c.parent.removeChild(c); } if (at < 0 || at > _held.length) { throw new RangeError("Error #2006", 2006); }
			_held.splice(at, 0, c); c.__under(this); return c;
		}
		public function removeChild(c:DisplayObject):DisplayObject { var at:int = _held.indexOf(c); if (at < 0) { throw new ArgumentError("Error #2025", 2025); } _held.splice(at, 1); c.__under(null); return c; }
		public function removeChildAt(at:int):DisplayObject { return removeChild(getChildAt(at)); }
		public function getChildAt(at:int):DisplayObject { if (at < 0 || at >= _held.length) { throw new RangeError("Error #2006", 2006); } return _held[at]; }
		public function getChildIndex(c:DisplayObject):int { var at:int = _held.indexOf(c); if (at < 0) { throw new ArgumentError("Error #2025", 2025); } return at; }
		public function getChildByName(name:String):DisplayObject { for each (var c:DisplayObject in _held) { if (c.name == name) { return c; } } return null; }
		public function contains(c:DisplayObject):Boolean { for (var p:* = c; p != null; p = p.parent) { if (p == this) { return true; } } return false; }
		override public function __span(m:Matrix):Rectangle { var all:Rectangle = new Rectangle(); for each (var c:DisplayObject in _held) { var own:Matrix = c.__matrix(); own.concat(m); all = all.union(c.__span(own)); } return all; }
	}
}
----
package flash.display {
	import flash.geom.*;
	public class Sprite extends DisplayObjectContainer {
		private var _drawn:Graphics = new Graphics(); public function Sprite() { super(); }
		public function get graphics():Graphics { return _drawn; }
		override public function __span(m:Matrix):Rectangle { return seen(_drawn.__span(), m).union(super.__span(m)); }
	}
}
----
package flash.display {
	public dynamic class MovieClip extends Sprite {
		private var _frame:int = 1; public function MovieClip() { super(); }
		public function get currentFrame():int { return _frame; }
		public function get totalFrames():int { return 1; }
		public function stop():void {}
		public function play():void {}
		public function gotoAndStop(frame:*):void { _frame = int(frame); }
		public function gotoAndPlay(frame:*):void { _frame = int(frame); }
		// (the frame scripts of a clip that never plays)
		public function addFrameScript(...scripts):void {}
	}
}
----
package flash.media { import flash.events.EventDispatcher; public class Sound extends EventDispatcher { public function Sound(stream:* = null, context:* = null) { super(); } } }
