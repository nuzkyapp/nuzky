import type { ExpoWebGLRenderingContext as GL } from 'expo-gl';

import take from '../../../assets/welcome/take.json';
import type { Program } from './gl';

type Sprite = { u0: number; v0: number; u1: number; v1: number; w: number; h: number; ox?: number; oy?: number };
export const SPRITES = take.sprites as Record<string, Sprite>;

const MOST = 700;
const FLOATS = 9;

type Look = {
  width?: number;
  height?: number;
  /** Clockwise, in radians, about `originX` and `originY`, which count from the picture's top left corner. */
  turn?: number;
  originX?: number;
  originY?: number;
  scaleX?: number;
  scaleY?: number;
  alpha?: number;
};

/** Many pictures of one sheet in one draw call. */
export class Quads {
  private data = new Float32Array(MOST * 4 * FLOATS);
  private count = 0;
  private vertices: WebGLBuffer;
  private indices: WebGLBuffer;

  constructor(private gl: GL) {
    this.vertices = gl.createBuffer();
    this.indices = gl.createBuffer();
    const order = new Uint16Array(MOST * 6);
    for (let i = 0; i < MOST; i++) order.set([0, 1, 2, 2, 1, 3].map((corner) => i * 4 + corner), i * 6);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indices);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, order, gl.STATIC_DRAW);
  }

  /** Puts a picture so that its origin, the middle unless told, lies at `x`, `y`. */
  sprite(name: string, x: number, y: number, look: Look = {}) {
    const s = SPRITES[name];
    const width = look.width ?? s.w;
    const height = look.height ?? s.h;
    this.quad(s, x, y, width, height, look.originX ?? width / 2, look.originY ?? height / 2, look, 1, 1, 1, 0);
  }

  /** A plain rectangle, its middle at `x`, `y`. */
  bar(x: number, y: number, width: number, height: number, [r, g, b]: readonly [number, number, number], alpha: number) {
    const s = SPRITES.gI4;
    const u = (s.u0 + s.u1) / 2;
    const v = (s.v0 + s.v1) / 2;
    this.quad({ u0: u, v0: v, u1: u, v1: v, w: 1, h: 1 }, x, y, width, height, width / 2, height / 2, { alpha }, r, g, b, 1);
  }

  private quad(s: Sprite, x: number, y: number, w: number, h: number, ox: number, oy: number, look: Look, r: number, g: number, b: number, tint: number) {
    if (this.count >= MOST) return;
    const { turn = 0, scaleX = 1, scaleY = 1, alpha = 1 } = look;
    const cos = Math.cos(turn);
    const sin = Math.sin(turn);
    let at = this.count++ * 4 * FLOATS;
    for (let corner = 0; corner < 4; corner++) {
      const right = corner & 1;
      const bottom = corner >> 1;
      const dx = (right * w - ox) * scaleX;
      const dy = (bottom * h - oy) * scaleY;
      this.data[at++] = x + dx * cos - dy * sin;
      this.data[at++] = y + dx * sin + dy * cos;
      this.data[at++] = right ? s.u1 : s.u0;
      this.data[at++] = bottom ? s.v1 : s.v0;
      this.data[at++] = r;
      this.data[at++] = g;
      this.data[at++] = b;
      this.data[at++] = alpha;
      this.data[at++] = tint;
    }
  }

  /** Draws what was put since the last time. */
  flush({ program, at }: Program, map: readonly number[]) {
    if (this.count === 0) return;
    const { gl } = this;
    gl.useProgram(program);
    gl.uniform4f(at.u_map, map[0], map[1], map[2], map[3]);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vertices);
    gl.bufferData(gl.ARRAY_BUFFER, this.data.subarray(0, this.count * 4 * FLOATS), gl.DYNAMIC_DRAW);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indices);
    [2, 2, 4, 1].reduce((offset, size, i) => {
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i, size, gl.FLOAT, false, FLOATS * 4, offset * 4);
      return offset + size;
    }, 0);
    gl.drawElements(gl.TRIANGLES, this.count * 6, gl.UNSIGNED_SHORT, 0);
    for (const i of [1, 2, 3]) gl.disableVertexAttribArray(i);
    this.count = 0;
  }
}
