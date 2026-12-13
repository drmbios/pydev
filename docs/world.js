// pydev site: the 3D level map behind the page.
//
// Each tab is a level on a winding road: a hexagonal platform carrying an
// object for its language (a C made of a torus arc, two Python serpents, a
// Rust gear, a Bloch sphere for OpenQASM, a terminal for the shell, a build
// grid for Make, crates for the tool inventory and an obelisk for the log).
// Switching tabs flies the camera to that level. Colours come from the CSS
// skin, so the scene follows the skin switcher.
//
// Progressive enhancement: without WebGL, or before this module loads, the
// page shows a CSS backdrop. Readers who ask for reduced motion get a still
// scene that jumps between levels instead of flying.

import {
  WebGLRenderer, Scene, PerspectiveCamera, Color, FogExp2, HemisphereLight, DirectionalLight,
  Group, Mesh, MeshStandardMaterial, MeshBasicMaterial, LineBasicMaterial, LineSegments, Line,
  EdgesGeometry, CylinderGeometry, IcosahedronGeometry, TorusGeometry, TubeGeometry, Curve,
  Vector3, CatmullRomCurve3, ExtrudeGeometry, Shape, Path, SphereGeometry, BoxGeometry,
  PlaneGeometry, BufferGeometry, Float32BufferAttribute, Points, PointsMaterial, Sprite,
  SpriteMaterial, CanvasTexture, AdditiveBlending, GridHelper, SRGBColorSpace, DoubleSide,
} from './vendor/three.min.js';

export const LEVELS = ['start', 'c', 'python', 'rust', 'qasm', 'shell', 'make', 'tools', 'log'];

// Where each level sits on the road: a gentle S-curve receding into the fog.
export const levelPosition = (index) => new Vector3(Math.sin(index * 1.05) * 13, 0, -index * 20);

// ---------- colours from the active CSS skin ----------

export function readSkin(root = document.documentElement) {
  const css = getComputedStyle(root);
  const pick = (name, fallback) => (css.getPropertyValue(name).trim() || fallback);
  return {
    bg: new Color(pick('--bg', '#0b0c0d')),
    panel: new Color(pick('--panel', '#111315')),
    line: new Color(pick('--line-2', '#30353a')),
    text: new Color(pick('--text', '#e6e3da')),
    accent: new Color(pick('--accent', '#f2b134')),
    accent2: new Color(pick('--accent-2', '#7ee787')),
  };
}

// ---------- small helpers ----------

function glowTexture() {
  const size = 128;
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext('2d');
  const gradient = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  gradient.addColorStop(0, 'rgba(255,255,255,1)');
  gradient.addColorStop(0.25, 'rgba(255,255,255,0.45)');
  gradient.addColorStop(1, 'rgba(255,255,255,0)');
  ctx.fillStyle = gradient;
  ctx.fillRect(0, 0, size, size);
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  return texture;
}

class Helix extends Curve {
  constructor(phase, turns = 2, radius = 1.05, height = 4.2) {
    super();
    Object.assign(this, { phase, turns, radius, height });
  }

  getPoint(t, target = new Vector3()) {
    const angle = t * Math.PI * 2 * this.turns + this.phase;
    return target.set(Math.cos(angle) * this.radius, (t - 0.5) * this.height, Math.sin(angle) * this.radius);
  }
}

function gearShape(teeth = 10, inner = 1.35, outer = 1.8, hole = 0.55) {
  const shape = new Shape();
  const step = (Math.PI * 2) / teeth;
  for (let i = 0; i < teeth; i += 1) {
    const a = i * step;
    const points = [
      [inner, a], [outer, a + step * 0.12], [outer, a + step * 0.45], [inner, a + step * 0.57],
    ];
    points.forEach(([r, angle], j) => {
      const x = Math.cos(angle) * r;
      const y = Math.sin(angle) * r;
      if (i === 0 && j === 0) shape.moveTo(x, y);
      else shape.lineTo(x, y);
    });
  }
  shape.closePath();
  const bore = new Path();
  bore.absarc(0, 0, hole, 0, Math.PI * 2, true);
  shape.holes.push(bore);
  return shape;
}

// ---------- the world ----------

export function buildWorld({ mobile = false } = {}) {
  const skin = readSkin();
  const scene = new Scene();
  scene.background = skin.bg.clone();
  scene.fog = new FogExp2(skin.bg.clone(), 0.018);

  // Materials are shared so a skin change is a handful of colour updates.
  const mats = {
    accent: new MeshStandardMaterial({ color: skin.accent, emissive: skin.accent, emissiveIntensity: 0.35, flatShading: true, roughness: 0.45, metalness: 0.2 }),
    accent2: new MeshStandardMaterial({ color: skin.accent2, emissive: skin.accent2, emissiveIntensity: 0.3, flatShading: true, roughness: 0.5, metalness: 0.1 }),
    stone: new MeshStandardMaterial({ color: skin.panel, flatShading: true, roughness: 0.9, metalness: 0.05 }),
    wire: new MeshBasicMaterial({ color: skin.accent, wireframe: true, transparent: true, opacity: 0.35 }),
    edge: new LineBasicMaterial({ color: skin.accent, transparent: true, opacity: 0.9 }),
    edgeDim: new LineBasicMaterial({ color: skin.line, transparent: true, opacity: 0.8 }),
    glow: new SpriteMaterial({ map: glowTexture(), color: skin.accent, blending: AdditiveBlending, depthWrite: false, transparent: true, opacity: 0.55 }),
    stars: new PointsMaterial({ color: skin.text, size: 0.35, sizeAttenuation: true, transparent: true, opacity: 0.75, depthWrite: false }),
    road: new MeshStandardMaterial({ color: skin.accent, emissive: skin.accent, emissiveIntensity: 0.6, roughness: 0.4 }),
    packet: new MeshBasicMaterial({ color: skin.accent2 }),
  };

  scene.add(new HemisphereLight(0xffffff, 0x222222, 1.4));
  const sun = new DirectionalLight(0xffffff, 1.6);
  sun.position.set(12, 20, 8);
  scene.add(sun);

  // Ground grid: the "synthwave floor" that the fog swallows in the distance.
  let grid = null;
  const makeGrid = () => {
    if (grid) { scene.remove(grid); grid.geometry.dispose(); grid.material.dispose(); }
    grid = new GridHelper(700, 140, readSkin().accent, readSkin().line);
    grid.material.transparent = true;
    grid.material.opacity = 0.28;
    grid.position.set(0, -2.2, -80);
    scene.add(grid);
  };
  makeGrid();

  // Stars.
  const starCount = mobile ? 450 : 1100;
  const starPositions = [];
  for (let i = 0; i < starCount; i += 1) {
    starPositions.push((Math.random() - 0.5) * 420, Math.random() * 140 + 6, -Math.random() * 360 + 60);
  }
  const starGeometry = new BufferGeometry();
  starGeometry.setAttribute('position', new Float32BufferAttribute(starPositions, 3));
  const stars = new Points(starGeometry, mats.stars);
  scene.add(stars);

  // The road between levels, with data packets running along it.
  const roadPoints = LEVELS.map((_, i) => levelPosition(i).add(new Vector3(0, -1.2, 0)));
  roadPoints.unshift(levelPosition(-1).add(new Vector3(0, -1.2, 0)));
  roadPoints.push(levelPosition(LEVELS.length).add(new Vector3(0, -1.2, 0)));
  const roadCurve = new CatmullRomCurve3(roadPoints);
  scene.add(new Mesh(new TubeGeometry(roadCurve, 400, 0.12, 6, false), mats.road));
  const packets = [];
  const packetGeometry = new BoxGeometry(0.35, 0.35, 0.35);
  for (let i = 0; i < (mobile ? 10 : 22); i += 1) {
    const packet = new Mesh(packetGeometry, mats.packet);
    packet.userData.offset = i / (mobile ? 10 : 22);
    packets.push(packet);
    scene.add(packet);
  }

  // Levels.
  const levels = LEVELS.map((id, index) => {
    const group = new Group();
    group.position.copy(levelPosition(index));
    group.userData.id = id;

    const platformGeometry = new CylinderGeometry(4.2, 4.7, 1, 6);
    const platform = new Mesh(platformGeometry, mats.stone);
    platform.position.y = -1.6;
    group.add(platform);
    const rim = new LineSegments(new EdgesGeometry(platformGeometry), mats.edgeDim);
    rim.position.copy(platform.position);
    group.add(rim);

    const glow = new Sprite(mats.glow);
    glow.scale.set(9, 9, 1);
    glow.position.y = 1.2;
    group.add(glow);

    const relic = new Group();
    relic.position.y = 1.6;
    buildRelic(id, relic, mats);
    group.add(relic);

    scene.add(group);
    return { id, group, relic, rim, glow, scale: 1 };
  });

  const applySkin = () => {
    const next = readSkin();
    scene.background.copy(next.bg);
    scene.fog.color.copy(next.bg);
    mats.accent.color.copy(next.accent); mats.accent.emissive.copy(next.accent);
    mats.accent2.color.copy(next.accent2); mats.accent2.emissive.copy(next.accent2);
    mats.road.color.copy(next.accent); mats.road.emissive.copy(next.accent);
    mats.stone.color.copy(next.panel);
    mats.wire.color.copy(next.accent);
    mats.edge.color.copy(next.accent);
    mats.edgeDim.color.copy(next.line);
    mats.glow.color.copy(next.accent);
    mats.stars.color.copy(next.text);
    mats.packet.color.copy(next.accent2);
    levels.forEach((level) => level.relic.userData.repaint && level.relic.userData.repaint(next));
    makeGrid();
  };

  const tick = (time) => {
    const t = time / 1000;
    stars.rotation.y = t * 0.004;
    packets.forEach((packet) => {
      roadCurve.getPointAt((packet.userData.offset + t * 0.012) % 1, packet.position);
      packet.rotation.set(t * 2, t * 1.4, 0);
    });
    levels.forEach((level) => {
      if (level.relic.userData.animate) level.relic.userData.animate(t, level.active);
      level.relic.position.y = 1.6 + Math.sin(t * 1.2 + level.group.position.z) * 0.18;
      const target = level.active ? 1.25 : 1;
      level.scale += (target - level.scale) * 0.08;
      level.relic.scale.setScalar(level.scale);
      level.rim.material = level.active ? mats.edge : mats.edgeDim;
    });
  };

  return { scene, levels, applySkin, tick, mats };
}

// One object per level. Each may set userData.animate(t, active) and
// userData.repaint(skin) for parts with colours of their own.
export function buildRelic(id, relic, mats) {
  switch (id) {
    case 'start': {
      const core = new Mesh(new IcosahedronGeometry(1.5, 0), mats.accent);
      const shell = new Mesh(new IcosahedronGeometry(2.2, 1), mats.wire);
      relic.add(core, shell);
      relic.userData.animate = (t) => { core.rotation.set(t * 0.4, t * 0.6, 0); shell.rotation.set(-t * 0.2, -t * 0.25, 0); };
      break;
    }
    case 'c': {
      // A "C": three quarters of a torus, opening to the right.
      const letter = new Mesh(new TorusGeometry(1.7, 0.5, 6, 22, Math.PI * 1.5), mats.accent);
      letter.rotation.z = Math.PI / 4;
      const frame = new LineSegments(new EdgesGeometry(new BoxGeometry(4.6, 4.6, 1.6)), mats.edgeDim);
      relic.add(letter, frame);
      relic.userData.animate = (t) => { relic.rotation.y = Math.sin(t * 0.6) * 0.6; };
      break;
    }
    case 'python': {
      // Two intertwined serpents, as in the Python logo's two colours.
      const blue = new Mesh(new TubeGeometry(new Helix(0), 90, 0.28, 8), mats.accent);
      const yellow = new Mesh(new TubeGeometry(new Helix(Math.PI), 90, 0.28, 8), mats.accent2);
      const headA = new Mesh(new SphereGeometry(0.42, 10, 8), mats.accent);
      const headB = new Mesh(new SphereGeometry(0.42, 10, 8), mats.accent2);
      new Helix(0).getPoint(1, headA.position);
      new Helix(Math.PI).getPoint(0, headB.position);
      relic.add(blue, yellow, headA, headB);
      relic.userData.animate = (t) => { relic.rotation.y = t * 0.5; };
      break;
    }
    case 'rust': {
      const gear = new Mesh(new ExtrudeGeometry(gearShape(), { depth: 0.55, bevelEnabled: false }), mats.accent);
      gear.geometry.center();
      const hub = new Mesh(new TorusGeometry(0.55, 0.12, 6, 16), mats.accent2);
      relic.add(gear, hub);
      relic.userData.animate = (t, active) => { gear.rotation.z = -t * (active ? 0.9 : 0.4); hub.rotation.z = t; relic.rotation.y = Math.sin(t * 0.4) * 0.5; };
      break;
    }
    case 'qasm': {
      // A Bloch sphere with a precessing state vector.
      const sphere = new Mesh(new SphereGeometry(1.8, 16, 12), mats.wire);
      const equator = new Mesh(new TorusGeometry(1.8, 0.04, 4, 64), mats.accent);
      equator.rotation.x = Math.PI / 2;
      const vector = new Group();
      const shaft = new Mesh(new CylinderGeometry(0.06, 0.06, 1.8, 6), mats.accent2);
      shaft.position.y = 0.9;
      const tip = new Mesh(new SphereGeometry(0.22, 10, 8), mats.accent2);
      tip.position.y = 1.8;
      vector.add(shaft, tip);
      vector.rotation.z = 0.8;
      const precess = new Group();
      precess.add(vector);
      relic.add(sphere, equator, precess);
      relic.userData.animate = (t) => { precess.rotation.y = t * 1.1; sphere.rotation.y = -t * 0.15; };
      break;
    }
    case 'shell': {
      // A terminal monolith whose screen types a command.
      const body = new Mesh(new BoxGeometry(3.6, 2.6, 0.4), mats.stone);
      const bezel = new LineSegments(new EdgesGeometry(new BoxGeometry(3.6, 2.6, 0.4)), mats.edge);
      const canvas = document.createElement('canvas');
      canvas.width = 256; canvas.height = 160;
      const texture = new CanvasTexture(canvas);
      texture.colorSpace = SRGBColorSpace;
      const screen = new Mesh(new PlaneGeometry(3.2, 2.2), new MeshBasicMaterial({ map: texture, side: DoubleSide }));
      screen.position.z = 0.21;
      const stand = new Mesh(new BoxGeometry(0.5, 1.1, 0.4), mats.stone);
      stand.position.y = -1.85;
      relic.add(body, bezel, screen, stand);
      const lines = ['$ make check-all', 'C suite ...... ok', 'python ....... ok', 'rust ......... ok', 'contract: 96 ok'];
      let colours = { bg: '#000', fg: '#fff', ok: '#fff' };
      let last = -1;
      const draw = (step) => {
        const ctx = canvas.getContext('2d');
        ctx.fillStyle = colours.bg; ctx.fillRect(0, 0, 256, 160);
        ctx.font = 'bold 17px ui-monospace, Menlo, Consolas, monospace';
        lines.slice(0, Math.min(step, lines.length)).forEach((line, i) => {
          ctx.fillStyle = i === 0 ? colours.fg : colours.ok;
          ctx.fillText(line, 12, 28 + i * 27);
        });
        if (step % 2 === 0) { ctx.fillStyle = colours.fg; ctx.fillRect(12, 28 + Math.min(step, lines.length) * 27 - 16, 10, 18); }
        texture.needsUpdate = true;
      };
      relic.userData.repaint = (skin) => {
        colours = { bg: `#${skin.bg.getHexString()}`, fg: `#${skin.accent.getHexString()}`, ok: `#${skin.accent2.getHexString()}` };
        draw(Math.max(last, 0));
      };
      relic.userData.repaint(readSkin());
      relic.userData.animate = (t) => {
        const step = Math.floor(t * 1.5) % (lines.length + 4);
        if (step !== last) { last = step; draw(step); }
        relic.rotation.y = Math.sin(t * 0.5) * 0.35;
      };
      break;
    }
    case 'make': {
      // A 3×3 build grid whose blocks rise and settle, like targets building.
      const blocks = [];
      const geometry = new BoxGeometry(0.9, 1, 0.9);
      for (let x = -1; x <= 1; x += 1) {
        for (let z = -1; z <= 1; z += 1) {
          const block = new Mesh(geometry, (x + z) % 2 === 0 ? mats.accent : mats.accent2);
          block.position.set(x * 1.1, 0, z * 1.1);
          block.userData.phase = (x + 1) * 3 + (z + 1);
          blocks.push(block);
          relic.add(block);
        }
      }
      relic.userData.animate = (t) => {
        blocks.forEach((block) => {
          const h = 0.4 + Math.max(0, Math.sin(t * 1.6 - block.userData.phase * 0.55)) * 1.6;
          block.scale.y = h;
          block.position.y = h / 2 - 1;
        });
        relic.rotation.y = t * 0.3;
      };
      break;
    }
    case 'tools': {
      // Six crates, one per tool category, stacked 3-2-1.
      const geometry = new BoxGeometry(1.1, 1.1, 1.1);
      const edges = new EdgesGeometry(geometry);
      const crates = [];
      [[-1.2, -1], [0, -1], [1.2, -1], [-0.6, 0.1], [0.6, 0.1], [0, 1.2]].forEach(([x, y], i) => {
        const crate = new Mesh(geometry, i % 2 ? mats.accent2 : mats.stone);
        crate.position.set(x, y, 0);
        crate.add(new LineSegments(edges, mats.edge));
        crates.push(crate);
        relic.add(crate);
      });
      relic.userData.animate = (t) => {
        crates.forEach((crate, i) => { crate.rotation.y = Math.sin(t * 0.8 + i) * 0.25; });
        relic.rotation.y = Math.sin(t * 0.3) * 0.6;
      };
      break;
    }
    case 'log': {
      // An obelisk ringed by nine milestones, one for each log entry.
      const obelisk = new Mesh(new CylinderGeometry(0.35, 0.8, 4.2, 4), mats.stone);
      obelisk.add(new LineSegments(new EdgesGeometry(obelisk.geometry), mats.edge));
      relic.add(obelisk);
      const rings = [];
      for (let i = 0; i < 9; i += 1) {
        const ring = new Mesh(new TorusGeometry(1.1 + (i % 3) * 0.25, 0.05, 4, 40), i === 0 ? mats.accent : mats.accent2);
        ring.position.y = -1.8 + i * 0.45;
        ring.rotation.x = Math.PI / 2;
        rings.push(ring);
        relic.add(ring);
      }
      relic.userData.animate = (t) => { rings.forEach((ring, i) => { ring.rotation.z = t * (0.3 + i * 0.07) * (i % 2 ? 1 : -1); }); };
      break;
    }
    default:
      relic.add(new Mesh(new IcosahedronGeometry(1.2, 0), mats.accent));
  }
}

// ---------- start-up in the browser ----------

function webglAvailable() {
  try {
    const probe = document.createElement('canvas');
    return Boolean(window.WebGLRenderingContext && (probe.getContext('webgl2') || probe.getContext('webgl')));
  } catch {
    return false;
  }
}

function start() {
  const canvas = document.getElementById('world');
  const root = document.documentElement;
  if (!canvas || !webglAvailable()) {
    root.classList.add('no-webgl');
    return;
  }

  const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const mobile = window.matchMedia('(max-width: 720px)').matches;
  let renderer;
  try {
    renderer = new WebGLRenderer({ canvas, antialias: !mobile, powerPreference: 'low-power' });
  } catch {
    root.classList.add('no-webgl');
    return;
  }
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, mobile ? 1.25 : 1.75));
  renderer.outputColorSpace = SRGBColorSpace;

  const world = buildWorld({ mobile });
  const camera = new PerspectiveCamera(55, 1, 0.1, 400);

  const viewFor = (index) => {
    const p = levelPosition(index);
    // Sit to the side of each level so the platform frames the content.
    return { eye: p.clone().add(new Vector3(-5.5, 4.2, 13)), look: p.clone().add(new Vector3(-1.5, 1.2, 0)) };
  };
  const currentId = () => (document.querySelector('.panel.is-active') || {}).id || 'start';
  let target = Math.max(0, LEVELS.indexOf(currentId()));
  let from = viewFor(target);
  let to = from;
  let flightStart = 0;
  const FLIGHT_MS = 1700;
  const eye = from.eye.clone();
  const look = from.look.clone();
  const pointer = { x: 0, y: 0 };

  const setActive = () => world.levels.forEach((level, i) => { level.active = i === target; });
  setActive();

  const resize = () => {
    const width = window.innerWidth;
    const height = window.innerHeight;
    renderer.setSize(width, height, false);
    camera.aspect = width / height;
    camera.fov = width < 720 ? 68 : 55;
    camera.updateProjectionMatrix();
  };
  resize();
  window.addEventListener('resize', () => { resize(); if (reduce) frame(performance.now()); });

  const ease = (x) => (x < 0.5 ? 4 * x * x * x : 1 - ((-2 * x + 2) ** 3) / 2);
  function frame(now) {
    const progress = reduce ? 1 : Math.min(1, (now - flightStart) / FLIGHT_MS);
    const k = ease(progress);
    eye.lerpVectors(from.eye, to.eye, k);
    look.lerpVectors(from.look, to.look, k);
    // A little arc in the middle of the flight, like a jump between levels.
    eye.y += Math.sin(Math.PI * progress) * 3.5;
    camera.position.set(eye.x + pointer.x * 1.2, eye.y + pointer.y * 0.6, eye.z);
    camera.lookAt(look);
    world.tick(reduce ? 0 : now);
    renderer.render(world.scene, camera);
  }

  let running = false;
  const loop = (now) => {
    if (!running) return;
    frame(now);
    requestAnimationFrame(loop);
  };
  const play = () => {
    if (reduce || running || document.hidden) return;
    running = true;
    requestAnimationFrame(loop);
  };
  const pause = () => { running = false; };

  document.addEventListener('pydev:tab', (event) => {
    const index = LEVELS.indexOf(event.detail);
    if (index < 0 || index === target) return;
    from = { eye: eye.clone(), look: look.clone() };
    target = index;
    to = viewFor(target);
    flightStart = performance.now();
    setActive();
    if (reduce) frame(flightStart);
  });
  document.addEventListener('pydev:skin', () => {
    world.applySkin();
    if (reduce) frame(performance.now());
  });
  document.addEventListener('visibilitychange', () => (document.hidden ? pause() : play()));
  if (!reduce) {
    window.addEventListener('pointermove', (event) => {
      pointer.x = (event.clientX / window.innerWidth - 0.5) * 2;
      pointer.y = -(event.clientY / window.innerHeight - 0.5) * 2;
    }, { passive: true });
  }

  root.classList.add('has-world');
  frame(performance.now());
  play();
}

if (typeof document !== 'undefined' && document.getElementById('world')) start();
