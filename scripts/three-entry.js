// Source of docs/vendor/three.min.js: the parts of three.js that docs/world.js
// uses, bundled and minified so the site ships no unused code and makes no
// third-party requests. To rebuild after changing this list (or upgrading):
//
//   npm install --no-save three@0.187.0 esbuild@0.25.12
//   npx esbuild scripts/three-entry.js --bundle --format=esm --minify \
//       --banner:js="/* three.js r187 (MIT License, https://threejs.org/), tree-shaken by scripts/three-entry.js. See THREE-LICENSE.txt. */" \
//       --target=es2020 --legal-comments=none --outfile=docs/vendor/three.min.js
//
// three.js is MIT licensed; see docs/vendor/THREE-LICENSE.txt.
export {
  WebGLRenderer, Scene, PerspectiveCamera, Color, FogExp2, HemisphereLight, DirectionalLight,
  Group, Mesh, MeshStandardMaterial, MeshBasicMaterial, LineBasicMaterial, LineSegments, Line,
  EdgesGeometry, CylinderGeometry, IcosahedronGeometry, TorusGeometry, TubeGeometry, Curve,
  Vector3, CatmullRomCurve3, ExtrudeGeometry, Shape, Path, SphereGeometry, BoxGeometry,
  PlaneGeometry, BufferGeometry, Float32BufferAttribute, Points, PointsMaterial, Sprite,
  SpriteMaterial, CanvasTexture, AdditiveBlending, GridHelper, SRGBColorSpace, DoubleSide,
} from 'three';
