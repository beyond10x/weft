// In-page probes, passed to `page.evaluate`. Each function is self-contained: Playwright sends its
// source to the page, so none may use anything declared outside its own body. Copied from the
// documentation site's harness (`website/ux/probe.ts`), with two changes for the consoles: text cut
// off by a box that hides its overflow counts only where its full value is not in a title, and a
// box that scrolls sideways with content hidden must show a cue and be reachable by keyboard.

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Overflow {
  /**
   * `document` (the page is wider than the viewport, scrollable or not), `viewport` (an element cut
   * by the viewport's edge or parked past its right edge), `box` (ink past the block that holds it,
   * across or down), `cut` (text cut off by a box that hides its overflow, its full value in no
   * title) or `scroll` (a box that scrolls sideways with content hidden and no visible cue, or not
   * reachable by keyboard).
   */
  kind: 'document' | 'viewport' | 'box' | 'cut' | 'scroll';
  what: string;
  /** How far past, in CSS pixels. */
  by: number;
}

/**
 * Hard gate 1, docs variant: no horizontal page scroll and nothing a reader cannot reach. Vertical
 * page scroll is allowed, and so is content inside a box that scrolls on its own (a code block, a
 * wide table in its scroll container). A page wider than the viewport fails even when html or body
 * hides the overflow: what is past the right edge is then out of reach. An element entirely left
 * of or above the viewport (a skip link parked off-screen) does not count, and neither does text
 * hidden for screen readers only (a box of 2 px or less) nor ink a hiding box shows none of.
 */
export function overflow(): Overflow[] {
  const describe = (el: Element): string => {
    const id = el.id ? `#${el.id}` : '';
    const cls = typeof el.className === 'string' && el.className.trim() ? `.${el.className.trim().split(/\s+/).slice(0, 2).join('.')}` : '';
    const text = (el.textContent ?? '').replace(/\s+/g, ' ').trim().slice(0, 40);
    return `${el.tagName.toLowerCase()}${id}${cls}${text ? ` "${text}"` : ''}`;
  };
  const styles = new Map<Element, CSSStyleDeclaration>();
  const style = (el: Element): CSSStyleDeclaration => {
    let s = styles.get(el);
    if (!s) {
      s = getComputedStyle(el);
      styles.set(el, s);
    }
    return s;
  };
  const hides = (v: string) => v === 'hidden' || v === 'clip';
  const scrolls = (v: string) => v === 'auto' || v === 'scroll';
  const out: Overflow[] = [];
  const root = document.scrollingElement ?? document.documentElement;
  if (root.scrollWidth > window.innerWidth + 1) {
    const hidden = hides(style(document.documentElement).overflowX) || hides(style(document.body).overflowX);
    out.push({ kind: 'document', what: hidden ? 'document (past the right edge, out of reach: overflow-x hidden)' : 'document', by: root.scrollWidth - window.innerWidth });
  }
  const shown = (el: Element) => {
    for (let a: Element | null = el; a; a = a.parentElement) {
      const s = style(a);
      if (s.display === 'none' || s.visibility === 'hidden') return false;
    }
    return true;
  };
  /** An ancestor below body that scrolls (or hides) horizontally. */
  const boxedX = (el: Element) => {
    for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) {
      const x = style(a).overflowX;
      if (scrolls(x) || hides(x)) return true;
    }
    return false;
  };
  const cuts: { el: Element; by: number }[] = [];
  for (const el of Array.from(document.body.querySelectorAll('*'))) {
    if (el instanceof SVGElement && !(el instanceof SVGSVGElement)) continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    if (style(el).position === 'fixed' && (r.left >= window.innerWidth || r.right <= 0)) continue;
    const cutByViewport = (r.right > window.innerWidth + 1 && r.left < window.innerWidth) || (r.left < -1 && r.right > 0);
    const pastRight = r.left >= window.innerWidth - 1;
    if (!(cutByViewport || pastRight) || boxedX(el) || !shown(el)) continue;
    cuts.push({ el, by: Math.round(Math.max(r.right - window.innerWidth, -r.left)) });
  }
  // A cut element cuts its descendants too: report the outermost one.
  const cutSet = new Set(cuts.map((c) => c.el));
  for (const { el, by } of cuts) if (!el.parentElement || !cutSet.has(el.parentElement)) out.push({ kind: 'viewport', what: describe(el), by });
  // Ink: a run of text, an image or a drawing. It may not reach past the block that holds it,
  // across or down, unless a box on the way scrolls in that axis; and a box on the way that hides
  // its overflow may not cut it off. A layout idiom that widens an empty box (a negative margin
  // around padded columns) puts no ink past anything and does not count.
  const blockOf = (el: Element): Element => {
    for (let a: Element | null = el; a && a !== document.body; a = a.parentElement) {
      const d = style(a).display;
      if (d !== 'inline' && d !== 'contents' && !d.startsWith('inline') && !(a instanceof SVGElement && !(a instanceof SVGSVGElement))) return a;
    }
    return document.body;
  };
  const past = new Map<Element, number>();
  const cut = new Map<Element, number>();
  /** The text's full value is in a title on its holder or above it (an ellipsis with a tooltip). */
  const titled = (holder: Element, text: string): boolean => {
    const want = text.replace(/…/g, '').replace(/\s+/g, ' ').trim();
    if (!want) return false;
    for (let a: Element | null = holder; a && a !== document.body; a = a.parentElement) {
      const t = a.getAttribute('title');
      if (t && t.replace(/\s+/g, ' ').includes(want)) return true;
    }
    return false;
  };
  const note = (holder: Element, r: DOMRect, glyphs: boolean, text = '') => {
    if (r.width === 0 || r.height === 0 || !shown(holder)) return;
    // A glyph box is taller than a tight line (line-height below the font's own): the overhang
    // above and below the line box is the font's, not content past its box.
    const lineHeight = parseFloat(style(holder).lineHeight);
    const slack = !glyphs ? 0 : Number.isFinite(lineHeight) ? Math.max(0, (r.height - lineHeight) / 2) : r.height * 0.25;
    const down = (b: DOMRect) => Math.max(r.bottom - b.bottom, b.top - r.top) - slack;
    let sx = false;
    let sy = false;
    for (let a: Element | null = holder; a && a !== document.body; a = a.parentElement) {
      const s = style(a);
      const hx = hides(s.overflowX);
      const hy = hides(s.overflowY);
      if (hx || hy) {
        const b = a.getBoundingClientRect();
        // Hidden for screen readers only, or ink the box shows none of: not shown, so not cut.
        if (b.width <= 2 || b.height <= 2) return;
        if (r.right <= b.left || r.left >= b.right || r.bottom <= b.top || r.top >= b.bottom) return;
        const by = Math.max(hx && !sx ? Math.max(r.right - b.right, b.left - r.left) : 0, hy && !sy ? down(b) : 0);
        if (by > 1 && !(glyphs && titled(holder, text))) cut.set(a, Math.max(cut.get(a) ?? 0, Math.round(by)));
        return;
      }
      if (scrolls(s.overflowX)) sx = true;
      if (scrolls(s.overflowY)) sy = true;
    }
    const block = blockOf(holder);
    const b = block.getBoundingClientRect();
    const by = Math.max(sx ? 0 : Math.max(r.right - b.right, b.left - r.left), sy ? 0 : down(b));
    if (by > 1) past.set(block, Math.max(past.get(block) ?? 0, Math.round(by)));
  };
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!(node.nodeValue ?? '').trim() || !node.parentElement || /^(SCRIPT|STYLE|NOSCRIPT)$/.test(node.parentElement.tagName)) continue;
    range.selectNodeContents(node);
    for (const r of Array.from(range.getClientRects())) note(node.parentElement, r, true, node.nodeValue ?? '');
  }
  for (const el of Array.from(document.body.querySelectorAll('img, svg, video, canvas, iframe'))) {
    if (el instanceof SVGElement && el.parentElement?.closest('svg')) continue;
    note(el.parentElement ?? el, el.getBoundingClientRect(), false);
  }
  for (const [block, by] of past) out.push({ kind: 'box', what: describe(block), by });
  for (const [box, by] of cut) out.push({ kind: 'cut', what: describe(box), by });
  // A box that scrolls sideways with content hidden: allowed only with a visible cue (a scrollbar
  // that takes room, or an edge the page draws while the box carries `data-overflow`) and a Tab
  // stop, so a reader sees there is more and can reach it without a pointer.
  for (const el of Array.from(document.body.querySelectorAll('*'))) {
    if (!(el instanceof HTMLElement) || el.clientWidth === 0 || el.scrollWidth <= el.clientWidth + 1 || !shown(el)) continue;
    const s = style(el);
    if (!scrolls(s.overflowX)) continue;
    const bar = el.offsetHeight - el.clientHeight - parseFloat(s.borderTopWidth) - parseFloat(s.borderBottomWidth);
    if (bar <= 0 && !el.hasAttribute('data-overflow')) out.push({ kind: 'scroll', what: `${describe(el)} (no visible cue)`, by: el.scrollWidth - el.clientWidth });
    if (el.tabIndex < 0 && !el.querySelector('a[href], button, input, select, textarea, [tabindex="0"]')) {
      out.push({ kind: 'scroll', what: `${describe(el)} (not reachable by keyboard)`, by: el.scrollWidth - el.clientWidth });
    }
  }
  return out;
}

export interface Usable {
  inView: boolean;
  covered: boolean;
  navigation: boolean;
  box: Box;
  /** The nearest ancestor that scrolls sideways and holds the element out of view on its right, by index in `document.querySelectorAll('*')`; -1 for none. */
  scroller: number;
}

/**
 * What a screen-only user can do with one element: whether it is fully inside the viewport and not
 * covered at its centre (looking through `pointer-events: none`), whether it sits in a navigation
 * region, and, when it is out of view inside a box that scrolls sideways, which box.
 */
export function usable(el: Element, navigation: string[]): Usable {
  const r = el.getBoundingClientRect();
  const inView = r.width > 0 && r.height > 0 && r.left >= -0.5 && r.top >= -0.5 && r.right <= window.innerWidth + 0.5 && r.bottom <= window.innerHeight + 0.5;
  let covered = true;
  if (inView) {
    const lift = document.createElement('style');
    lift.textContent = '*, *::before, *::after { pointer-events: auto !important; }';
    document.head.appendChild(lift);
    try {
      const hit = document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2);
      covered = !hit || (hit !== el && !el.contains(hit));
    } finally {
      lift.remove();
    }
  }
  let scroller = -1;
  if (!inView) {
    for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) {
      const s = getComputedStyle(a);
      if ((s.overflowX === 'auto' || s.overflowX === 'scroll') && a.scrollWidth > a.clientWidth + 1) {
        const b = a.getBoundingClientRect();
        if (r.right > b.right + 0.5 && a.scrollLeft < a.scrollWidth - a.clientWidth - 1) scroller = Array.from(document.querySelectorAll('*')).indexOf(a);
        break;
      }
    }
  }
  return {
    inView,
    covered,
    navigation: navigation.some((sel) => Array.from(document.querySelectorAll(sel)).some((n) => n.contains(el))),
    box: { x: r.left, y: r.top, width: r.width, height: r.height },
    scroller,
  };
}


export interface Visibility {
  name: string;
  selector: string;
  ok: boolean;
  why: string;
}

/** Hard gate 2: each selector's first shown element is inside the viewport, not clipped and not covered. */
export function fullyVisible(required: { name: string; selector: string }[]): Visibility[] {
  const out: Visibility[] = [];
  // An overlay that lets the pointer through (pointer-events: none) still hides what is under it:
  // that is lifted while looking, once for every element of the call (adding the lift and removing
  // it restyle the whole page), and taken away before the call returns.
  let lift: HTMLStyleElement | null = null;
  try {
    for (const { name, selector } of required) {
      const found = Array.from(document.querySelectorAll(selector)).filter((el) => {
        const r = el.getBoundingClientRect();
        const s = getComputedStyle(el);
        return r.width > 0 && r.height > 0 && s.visibility !== 'hidden';
      });
      const el = found[0];
      if (!el) {
        out.push({ name, selector, ok: false, why: 'absent or not shown' });
        continue;
      }
      const r = el.getBoundingClientRect();
      let why = '';
      if (r.left < -0.5 || r.top < -0.5 || r.right > window.innerWidth + 0.5 || r.bottom > window.innerHeight + 0.5) {
        why = `outside the viewport (${Math.round(r.left)},${Math.round(r.top)} ${Math.round(r.width)}x${Math.round(r.height)})`;
      }
      for (let a = el.parentElement; !why && a && a !== document.body; a = a.parentElement) {
        const style = getComputedStyle(a);
        // A clip path or paint containment clips even a fixed descendant to the ancestor's box.
        const clips = style.clipPath !== 'none' || /paint|strict|content/.test(style.contain);
        if (style.overflowX === 'visible' && style.overflowY === 'visible' && !clips) continue;
        const c = a.getBoundingClientRect();
        if (r.left < c.left - 0.5 || r.top < c.top - 0.5 || r.right > c.right + 0.5 || r.bottom > c.bottom + 0.5) {
          why = `clipped by ${a.tagName.toLowerCase()}`;
        }
      }
      for (let a: Element | null = el; !why && a; a = a.parentElement) {
        if (Number(getComputedStyle(a).opacity) === 0) why = a === el ? 'at opacity 0' : `at opacity 0 inside ${a.tagName.toLowerCase()}`;
      }
      if (!why) {
        const inset = 2;
        const points: [number, number][] = [
          [(r.left + r.right) / 2, (r.top + r.bottom) / 2],
          [r.left + inset, r.top + inset],
          [r.right - inset, r.top + inset],
          [r.left + inset, r.bottom - inset],
          [r.right - inset, r.bottom - inset],
        ];
        // With the overlays lifted, walk down the stack at each point. An element above that paints
        // nothing (no background, no text of its own, no image) hides nothing.
        if (!lift) {
          lift = document.createElement('style');
          lift.textContent = '*, *::before, *::after { pointer-events: auto !important; }';
          document.head.appendChild(lift);
        }
        const paints = (e: Element): boolean => {
          const s = getComputedStyle(e);
          if (Number(s.opacity) === 0 || s.visibility === 'hidden') return false;
          if (/^(IMG|SVG|CANVAS|VIDEO|IFRAME|INPUT|BUTTON|SELECT|TEXTAREA)$/i.test(e.tagName)) return true;
          if (s.backgroundImage !== 'none') return true;
          const alpha = s.backgroundColor.match(/rgba?\(([^)]+)\)/)?.[1]?.split(/[ ,/]+/).filter(Boolean)[3];
          if (s.backgroundColor !== 'transparent' && (alpha === undefined || Number(alpha) > 0)) return true;
          return Array.from(e.childNodes).some((n) => n.nodeType === Node.TEXT_NODE && (n.nodeValue ?? '').trim() !== '');
        };
        points.forEach(([x, y], i) => {
          if (why) return;
          for (const hit of document.elementsFromPoint(x, y)) {
            if (hit === el || el.contains(hit)) return;
            if (hit.contains(el)) {
              // The element is not hit where its box is: a clip path or the like cuts it away. A
              // rounded corner does the same at a corner point, so only the centre counts.
              if (i === 0) why = `not shown at its centre ${Math.round(x)},${Math.round(y)}`;
              return;
            }
            // Drawn on the control and inside its box (the search field's magnifier icon): part of it.
            const h = hit.getBoundingClientRect();
            const onIt = h.left >= r.left - 0.5 && h.top >= r.top - 0.5 && h.right <= r.right + 0.5 && h.bottom <= r.bottom + 0.5;
            if (paints(hit) && !onIt) {
              why = `covered at ${Math.round(x)},${Math.round(y)} by ${hit.tagName.toLowerCase()}`;
              return;
            }
          }
          if (i === 0) why = `not shown at its centre ${Math.round(x)},${Math.round(y)}`;
        });
      }
      out.push({ name, selector, ok: !why, why: why || 'in view' });
    }
  } finally {
    lift?.remove();
  }
  return out;
}

/**
 * Where a text is: 1 inside a navigation region and in view, 2 elsewhere in view, 3 on the page but
 * not in view, 0 absent. A text at opacity 0, or under an element that paints over it (a sticky
 * header), is not in view.
 */
export function textGlance(args: { text: string; navigation: string[] }): number {
  const want = args.text.replace(/\s+/g, ' ');
  const regions = args.navigation.flatMap((s) => Array.from(document.querySelectorAll(s)));
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  const paints = (e: Element): boolean => {
    const s = getComputedStyle(e);
    if (Number(s.opacity) === 0 || s.visibility === 'hidden') return false;
    if (/^(IMG|SVG|CANVAS|VIDEO|IFRAME|INPUT|BUTTON|SELECT|TEXTAREA)$/i.test(e.tagName)) return true;
    if (s.backgroundImage !== 'none') return true;
    const alpha = s.backgroundColor.match(/rgba?\(([^)]+)\)/)?.[1]?.split(/[ ,/]+/).filter(Boolean)[3];
    if (s.backgroundColor !== 'transparent' && (alpha === undefined || Number(alpha) > 0)) return true;
    return Array.from(e.childNodes).some((n) => n.nodeType === Node.TEXT_NODE && (n.nodeValue ?? '').trim() !== '');
  };
  // Looking through pointer-events: none takes a lift of it, made once for the call (adding it and
  // removing it restyle the whole page) and taken away before the call returns.
  let lift: HTMLStyleElement | null = null;
  /** An element painted over the text's holder at a point, looking through pointer-events: none. */
  const covered = (holder: Element, x: number, y: number): boolean => {
    if (!lift) {
      lift = document.createElement('style');
      lift.textContent = '*, *::before, *::after { pointer-events: auto !important; }';
      document.head.appendChild(lift);
    }
    for (const hit of document.elementsFromPoint(x, y)) {
      if (hit === holder || holder.contains(hit) || hit.contains(holder)) return false;
      if (paints(hit)) return true;
    }
    return false;
  };
  let best = 0;
  try {
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const holder = node.parentElement?.closest('tr, p, li, figcaption, h1, h2, h3, h4, label, pre, td, th') ?? node.parentElement;
      if (!holder || !node.parentElement) continue;
      const text = ((holder instanceof HTMLElement ? holder.innerText : holder.textContent) ?? '').replace(/\s+/g, ' ').replace(/​/g, '');
      if (!text.includes(want)) continue;
      let hidden = false;
      for (let a: Element | null = node.parentElement; a; a = a.parentElement) {
        const s = getComputedStyle(a);
        if (s.visibility === 'hidden' || s.display === 'none' || Number(s.opacity) === 0) hidden = true;
      }
      if (hidden) continue;
      range.selectNodeContents(node);
      const r = range.getBoundingClientRect();
      if (r.width === 0 && r.height === 0) continue;
      const inView =
        r.left >= -0.5 &&
        r.top >= -0.5 &&
        r.right <= window.innerWidth + 0.5 &&
        r.bottom <= window.innerHeight + 0.5 &&
        !covered(node.parentElement, (r.left + r.right) / 2, (r.top + r.bottom) / 2);
      const level = inView ? (regions.some((n) => n.contains(node)) ? 1 : 2) : 3;
      if (best === 0 || level < best) best = level;
    }
  } finally {
    (lift as HTMLStyleElement | null)?.remove();
  }
  return best;
}

/**
 * A signature of what is rendered and where the page stands, to wait until it has settled. It
 * counts the Tab stops too: a box that becomes focusable once it measures its own overflow (a wide
 * table) changes the keyboard path after the text has settled.
 */
export function signature(): string {
  const stops = document.querySelectorAll('[tabindex], a[href], button, input').length;
  return `${location.href}|${Math.round(window.scrollY)}|${document.body.innerText.length}|${stops}`;
}

/**
 * Installed before every document (`addInitScript`): in the first animation frame in which
 * `notReady` shows after it did not (a page drawing its loading state), records where every element
 * stands, into `window.__uxLoading`, until `loadShift` reads it. Self-contained: sent to the page.
 */
export function loadingRecorder(notReady: string): void {
  const w = window as unknown as { __uxLoading: unknown };
  w.__uxLoading = null;
  let was = false;
  const tick = () => {
    const now = !!document.querySelector(notReady);
    if (now && !was && !w.__uxLoading && document.body) {
      const rects = new Map<Element, number[]>();
      for (const el of Array.from(document.body.querySelectorAll('*'))) {
        const r = el.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) rects.set(el, [r.left + window.scrollX, r.top + window.scrollY, r.width, r.height]);
      }
      w.__uxLoading = { rects, vw: window.innerWidth, vh: window.innerHeight, sx: window.scrollX, sy: window.scrollY };
    }
    was = now;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

/**
 * The layout shift of the last loading state recorded by `loadingRecorder` against the page as it
 * stands now, as one frame, by the formula of the browser's layout shift score: the share of the
 * viewport covered by the elements that moved (before or after, on an 8 px grid) times the farthest
 * any of them moved over the larger side of the viewport. Only elements in view before or after
 * count; an element added or removed (a skeleton) does not. Taken from two layouts, not from the
 * frames the browser happened to paint between them, so every run gives the same value: the
 * browser's own score depended on how many frames the reads of a page landed in (0.08 to 0.23 for
 * the same page). 0 when no loading state was recorded. Self-contained: sent to the page.
 */
export function loadShift(): number {
  const w = window as unknown as { __uxLoading: { rects: Map<Element, number[]>; vw: number; vh: number; sx: number; sy: number } | null };
  const s = w.__uxLoading;
  w.__uxLoading = null;
  if (!s) return 0;
  const inView = (x: number, y: number, wd: number, ht: number) => x < s.vw && y < s.vh && x + wd > 0 && y + ht > 0;
  const moved: number[][] = [];
  let far = 0;
  for (const [el, [x, y, wd, ht]] of s.rects) {
    if (!el.isConnected) continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    const nx = r.left + window.scrollX;
    const ny = r.top + window.scrollY;
    const by = Math.max(Math.abs(nx - x!), Math.abs(ny - y!));
    if (by < 1) continue;
    const before = [x! - s.sx, y! - s.sy, wd!, ht!];
    const after = [nx - s.sx, ny - s.sy, r.width, r.height];
    const seen = [before, after].filter((b) => inView(b[0]!, b[1]!, b[2]!, b[3]!));
    if (!seen.length) continue;
    moved.push(...seen);
    far = Math.max(far, by);
  }
  if (!moved.length) return 0;
  const grid = 8;
  let hit = 0;
  let all = 0;
  for (let gy = grid / 2; gy < s.vh; gy += grid) {
    for (let gx = grid / 2; gx < s.vw; gx += grid) {
      all += 1;
      if (moved.some(([x, y, wd, ht]) => gx >= x! && gx < x! + wd! && gy >= y! && gy < y! + ht!)) hit += 1;
    }
  }
  return Math.round((hit / all) * Math.min(1, far / Math.max(s.vw, s.vh)) * 1000) / 1000;
}
