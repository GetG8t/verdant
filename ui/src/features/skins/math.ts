/**
 * viewport.ts — a tiny, dependency-free 4x4 matrix helper + viewport state
 * shared by the skin renderer and the Skins view.
 */
export type Mat4 = Float32Array;

export function mat4Identity(out: Mat4 = new Float32Array(16)): Mat4 {
  out.fill(0);
  out[0] = out[5] = out[10] = out[15] = 1;
  return out;
}

// Column-major matrices: element (row r, col c) lives at index c * 4 + r.
export function mat4Multiply(a: Mat4, b: Mat4, out: Mat4 = new Float32Array(16)): Mat4 {
  const r = out === a || out === b ? new Float32Array(16) : out;
  for (let col = 0; col < 4; col++) {
    for (let row = 0; row < 4; row++) {
      let sum = 0;
      for (let k = 0; k < 4; k++) sum += a[k * 4 + row] * b[col * 4 + k];
      r[col * 4 + row] = sum;
    }
  }
  if (r !== out) out.set(r);
  return out;
}

export function mat4Perspective(fovYRad: number, aspect: number, near: number, far: number, out: Mat4 = new Float32Array(16)): Mat4 {
  const f = 1 / Math.tan(fovYRad / 2);
  out.fill(0);
  out[0] = f / aspect;
  out[5] = f;
  out[10] = (far + near) / (near - far);
  out[11] = -1;
  out[14] = (2 * far * near) / (near - far);
  return out;
}

export function mat4Translate(x: number, y: number, z: number, out: Mat4 = new Float32Array(16)): Mat4 {
  mat4Identity(out);
  out[12] = x;
  out[13] = y;
  out[14] = z;
  return out;
}

// Column-major: X rotation maps (x, y, z) → (x, y·c − z·s, y·s + z·c).
export function mat4RotateX(rad: number, out: Mat4 = new Float32Array(16)): Mat4 {
  mat4Identity(out);
  const c = Math.cos(rad);
  const s = Math.sin(rad);
  out[5] = c;
  out[6] = s;
  out[9] = -s;
  out[10] = c;
  return out;
}

// Column-major: Y rotation maps (x, y, z) → (x·c + z·s, y, −x·s + z·c).
export function mat4RotateY(rad: number, out: Mat4 = new Float32Array(16)): Mat4 {
  mat4Identity(out);
  const c = Math.cos(rad);
  const s = Math.sin(rad);
  out[0] = c;
  out[2] = -s;
  out[8] = s;
  out[10] = c;
  return out;
}

/**
 * Orbit-camera view matrix: keeps `(0, targetY, 0)` exactly at distance
 * `distance` in front of the camera while yaw/pitch circle around it.
 * Order matters: translating the target before rotating would push the whole
 * subject sideways (the bug that originally moved the character off-screen).
 */
export function mat4OrbitView(
  yaw: number,
  pitch: number,
  distance: number,
  targetY: number,
  out: Mat4 = new Float32Array(16),
): Mat4 {
  const rot = new Float32Array(16);
  mat4Multiply(mat4RotateX(pitch), mat4RotateY(yaw), rot);
  mat4Multiply(rot, mat4Translate(0, -targetY, 0), out);
  return mat4Multiply(mat4Translate(0, 0, -distance), out, out);
}

// Column-major: Z rotation maps (x, y, z) → (x·c − y·s, x·s + y·c, z).
export function mat4RotateZ(rad: number, out: Mat4 = new Float32Array(16)): Mat4 {
  mat4Identity(out);
  const c = Math.cos(rad);
  const s = Math.sin(rad);
  out[0] = c;
  out[1] = s;
  out[4] = -s;
  out[5] = c;
  return out;
}

export function mat4Scale(x: number, y: number, z: number, out: Mat4 = new Float32Array(16)): Mat4 {
  mat4Identity(out);
  // Column-major: diagonal entries live at 0 (x), 5 (y) and 10 (z).
  out[0] = x;
  out[5] = y;
  out[10] = z;
  return out;
}

/** Orbit viewport state: rotation around Y (rad), pitch around X (rad), zoom distance. */
export interface OrbitState {
  yaw: number;
  pitch: number;
  distance: number;
}

export const DEFAULT_ORBIT: OrbitState = { yaw: -0.55, pitch: -0.12, distance: 5.4 };

export function clampOrbit(state: OrbitState, minDist: number, maxDist: number, maxPitch = 0.9): OrbitState {
  return {
    yaw: state.yaw,
    pitch: Math.max(-maxPitch, Math.min(maxPitch, state.pitch)),
    distance: Math.max(minDist, Math.min(maxDist, state.distance)),
  };
}

/** Fit a model of given bounding height into the view distance. */
export function fitDistance(height: number, fovYRad: number, fill = 0.86): number {
  return height / (2 * Math.tan(fovYRad / 2)) / fill;
}
