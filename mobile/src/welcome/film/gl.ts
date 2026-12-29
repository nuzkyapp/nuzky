import { Asset } from 'expo-asset';
import type { ExpoWebGLRenderingContext as GL } from 'expo-gl';

/** A shader pair with its uniforms looked up once. */
export type Program = { program: WebGLProgram; at: Record<string, WebGLUniformLocation | null> };

function shader(gl: GL, type: number, source: string) {
  const made = gl.createShader(type);
  if (!made) throw new Error('No shader');
  gl.shaderSource(made, source);
  gl.compileShader(made);
  if (!gl.getShaderParameter(made, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(made) ?? 'A shader did not compile');
  return made;
}

/** Links a program whose attributes stand in the order of `attributes`. */
export function link(gl: GL, vertex: string, fragment: string, attributes: string[]): Program {
  const program = gl.createProgram();
  gl.attachShader(program, shader(gl, gl.VERTEX_SHADER, vertex));
  gl.attachShader(program, shader(gl, gl.FRAGMENT_SHADER, fragment));
  attributes.forEach((name, i) => gl.bindAttribLocation(program, i, name));
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program) ?? 'A program did not link');
  const names = [...`${vertex}${fragment}`.matchAll(/uniform\s+\w+\s+(\w+)\s*;/g)].map((found) => found[1]);
  return { program, at: Object.fromEntries(names.map((name) => [name, gl.getUniformLocation(program, name)])) };
}

function texture(gl: GL) {
  const made = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, made);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  return made;
}

/** The files of the bundled pictures, which expo-gl reads from the disk. A released Android app keeps them as resources
 * and names only those, so each is copied to the cache once. */
export function pictureFiles(modules: number[]): Promise<string[]> {
  return Promise.all(
    modules.map(async (module) => {
      const asset = await Asset.fromModule(module).downloadAsync();
      if (asset.localUri?.startsWith('file://')) return asset.localUri;
      const copy = await new Asset({ name: asset.name, type: asset.type, hash: asset.hash, uri: asset.uri }).downloadAsync();
      return copy.localUri ?? copy.uri;
    }),
  );
}

export function picture(gl: GL, localUri: string) {
  const made = texture(gl);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, { localUri } as unknown as TexImageSource);
  return made;
}

/** A texture that is drawn into. */
export function target(gl: GL, width: number, height: number) {
  const image = texture(gl);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
  const frame = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, image, 0);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  return { image, frame };
}
