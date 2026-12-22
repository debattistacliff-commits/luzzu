// Luzzu fixes: small stand-ins for web features Servo does not have yet.
(function () {
  if (typeof window === 'undefined' || window.IntersectionObserver) return;
  // IntersectionObserver: tells a page when something scrolls into view
  // (lazy pictures, "load more", animations). Checked on scroll, resize and twice a second.
  function entry(t) {
    var r = t.getBoundingClientRect(), vw = innerWidth, vh = innerHeight;
    var l = Math.max(r.left, 0), tp = Math.max(r.top, 0), rt = Math.min(r.right, vw), bt = Math.min(r.bottom, vh);
    var iw = Math.max(0, rt - l), ih = Math.max(0, bt - tp), area = r.width * r.height, ia = iw * ih;
    var inside = ia > 0 || (area === 0 && r.bottom >= 0 && r.top <= vh && r.right >= 0 && r.left <= vw);
    return {
      target: t, time: performance.now(), boundingClientRect: r, isIntersecting: inside,
      intersectionRatio: area ? ia / area : (inside ? 1 : 0),
      intersectionRect: { x: l, y: tp, left: l, top: tp, right: l + iw, bottom: tp + ih, width: iw, height: ih },
      rootBounds: { x: 0, y: 0, left: 0, top: 0, right: vw, bottom: vh, width: vw, height: vh }
    };
  }
  var all = [], pending = false;
  function schedule() {
    if (pending) return;
    pending = true;
    setTimeout(function () {
      pending = false;
      for (var i = 0; i < all.length; i++) if (all[i]._t.length) all[i]._check();
    }, 60);
  }
  function IO(cb, opt) {
    opt = opt || {};
    this._cb = cb; this._t = []; this._last = new Map();
    this.root = opt.root || null; this.rootMargin = opt.rootMargin || '0px';
    var th = opt.threshold; this.thresholds = Array.isArray(th) ? th : [th || 0];
    all.push(this);
  }
  IO.prototype.observe = function (t) { if (this._t.indexOf(t) < 0) { this._t.push(t); schedule(); } };
  IO.prototype.unobserve = function (t) { var i = this._t.indexOf(t); if (i >= 0) this._t.splice(i, 1); this._last.delete(t); };
  IO.prototype.disconnect = function () { this._t = []; this._last = new Map(); };
  IO.prototype.takeRecords = function () { return []; };
  IO.prototype._check = function () {
    var out = [], self = this;
    this._t.forEach(function (t) {
      var e = entry(t), lvl = 0;
      self.thresholds.forEach(function (th) { if (e.isIntersecting && e.intersectionRatio >= th) lvl++; });
      var k = (e.isIntersecting ? 100 : 0) + lvl;
      if (self._last.get(t) !== k) { self._last.set(t, k); out.push(e); }
    });
    if (out.length) { try { this._cb(out, this); } catch (err) { setTimeout(function () { throw err; }); } }
  };
  addEventListener('scroll', schedule, true);
  addEventListener('resize', schedule);
  setInterval(schedule, 500);
  window.IntersectionObserver = IO;
  window.IntersectionObserverEntry = function () {};
})();
