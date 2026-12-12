import { cssVar, hexToRgb } from "../../../../../utils/cssColor";
import { springValue } from "../../../../../utils/springValue";
import { olympus } from "./olympus";
import { fragmentShader, vertexShader } from "./shader";

const maxPixelRatio = 1.5;
const lens = 0.36;
const orbitRadius = 1.32;
const eyeHeight = 0.034;
const lookHeight = 0.05;
const baseYaw = 0.32;
const reachYaw = 0.22;
const reachPitch = 0.018;
const introSeconds = 2.8;
const introYaw = 0.12;
const introPitch = 0.016;

export type TerrainView = { yaw: number };

function compile(gl: WebGL2RenderingContext, type: number, source: string) {
	const shader = gl.createShader(type);
	if (!shader) throw new Error("shader");
	gl.shaderSource(shader, source);
	gl.compileShader(shader);
	if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
		throw new Error(gl.getShaderInfoLog(shader) ?? "shader");
	}
	return shader;
}

function link(gl: WebGL2RenderingContext) {
	const program = gl.createProgram();
	gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, vertexShader));
	gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, fragmentShader));
	gl.linkProgram(program);
	if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
		throw new Error(gl.getProgramInfoLog(program) ?? "program");
	}
	return program;
}

function smootherstep(x: number) {
	const t = Math.min(1, Math.max(0, x));
	return t * t * t * (t * (t * 6 - 15) + 10);
}

export function startTerrain(
	canvas: HTMLCanvasElement,
	{
		reduced,
		onView,
		onReady,
		onFail,
	}: {
		reduced: boolean;
		onView: (view: TerrainView) => void;
		onReady: () => void;
		onFail: () => void;
	},
): () => void {
	const context = canvas.getContext("webgl2", {
		alpha: true,
		premultipliedAlpha: true,
		antialias: false,
	});
	if (!context) {
		onFail();
		return () => {};
	}
	const gl: WebGL2RenderingContext = context;
	let program: WebGLProgram;
	try {
		program = link(gl);
	} catch {
		onFail();
		return () => {};
	}

	const root = document.documentElement;
	const colour = (name: string) => hexToRgb(cssVar(root, name));
	// biome-ignore lint/correctness/useHookAtTopLevel: WebGL call, not a React hook
	gl.useProgram(program);
	const buffer = gl.createBuffer();
	gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
	gl.bufferData(
		gl.ARRAY_BUFFER,
		new Float32Array([-1, -1, 3, -1, -1, 3]),
		gl.STATIC_DRAW,
	);
	const position = gl.getAttribLocation(program, "aPosition");
	gl.enableVertexAttribArray(position);
	gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);

	const uniform = (name: string) => gl.getUniformLocation(program, name);
	gl.uniform1f(uniform("uLens"), lens);
	gl.uniform1f(uniform("uMinMeters"), olympus.minMeters);
	gl.uniform1f(uniform("uMaxMeters"), olympus.maxMeters);
	gl.uniform1f(uniform("uPlainMeters"), olympus.plainMeters);
	gl.uniform1f(
		uniform("uScale"),
		(2 / (olympus.spanKm * 1000)) * olympus.exaggeration,
	);
	const sunLength = Math.hypot(-0.62, 0.36, 0.7);
	gl.uniform3f(
		uniform("uSunDir"),
		-0.62 / sunLength,
		0.36 / sunLength,
		0.7 / sunLength,
	);
	gl.uniform3f(uniform("uSky"), ...colour("--color-sky"));
	gl.uniform3f(uniform("uSkyLight"), ...colour("--color-sky-light"));
	gl.uniform3f(uniform("uGround"), ...colour("--color-ground"));
	gl.uniform3f(uniform("uGroundDeep"), ...colour("--color-ground-deep"));
	gl.uniform3f(uniform("uSpace"), ...colour("--color-space"));
	const eyeUniform = uniform("uEye");
	const targetUniform = uniform("uTarget");
	const resolutionUniform = uniform("uResolution");
	const pixelUniform = uniform("uPixel");

	const yaw = springValue("NUDGE");
	const pitch = springValue("NUDGE");
	let loaded = false;
	let introStart = reduced ? Number.NEGATIVE_INFINITY : -1;
	let frame = 0;
	let last = 0;

	function draw(now: number) {
		if (!loaded) return false;
		if (introStart < 0) introStart = now;
		const intro = smootherstep((now - introStart) / 1000 / introSeconds);
		const loop = Math.PI * 2 * intro;
		const angle = baseYaw + yaw.value + Math.sin(loop) * introYaw;
		const lift = pitch.value + (Math.sin(loop * 2) / 2) * introPitch;
		const eyeX = Math.sin(angle) * orbitRadius;
		const eyeZ = Math.cos(angle) * orbitRadius;
		gl.viewport(0, 0, canvas.width, canvas.height);
		gl.uniform3f(eyeUniform, eyeX, eyeHeight + lift, eyeZ);
		gl.uniform3f(targetUniform, 0, lookHeight + lift * 0.5, 0);
		gl.uniform2f(resolutionUniform, canvas.width, canvas.height);
		gl.uniform1f(pixelUniform, (2 * lens) / canvas.height);
		gl.drawArrays(gl.TRIANGLES, 0, 3);
		onView({ yaw: angle });
		return intro < 1;
	}

	function tick(now: number) {
		const seconds = last ? Math.min(0.05, (now - last) / 1000) : 0;
		last = now;
		yaw.step(seconds);
		pitch.step(seconds);
		const introRunning = draw(now);
		if (introRunning || !yaw.resting() || !pitch.resting()) {
			frame = requestAnimationFrame(tick);
		} else {
			frame = 0;
			last = 0;
		}
	}

	function wake() {
		if (!frame) frame = requestAnimationFrame(tick);
	}

	function resize() {
		const ratio = Math.min(window.devicePixelRatio || 1, maxPixelRatio);
		canvas.width = Math.round(canvas.clientWidth * ratio);
		canvas.height = Math.round(canvas.clientHeight * ratio);
		wake();
	}
	const observer = new ResizeObserver(resize);
	observer.observe(canvas);

	function pointer(event: PointerEvent) {
		if (reduced) return;
		yaw.target = ((event.clientX / window.innerWidth) * 2 - 1) * reachYaw;
		pitch.target = (1 - (event.clientY / window.innerHeight) * 2) * reachPitch;
		wake();
	}
	window.addEventListener("pointermove", pointer);

	let cancelled = false;
	fetch(olympus.src)
		.then((response) => response.blob())
		.then((blob) =>
			createImageBitmap(blob, {
				colorSpaceConversion: "none",
				premultiplyAlpha: "none",
			}),
		)
		.then((bitmap) => {
			if (cancelled) return;
			const texture = gl.createTexture();
			gl.activeTexture(gl.TEXTURE0);
			gl.bindTexture(gl.TEXTURE_2D, texture);
			gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
			gl.texImage2D(
				gl.TEXTURE_2D,
				0,
				gl.RGB8,
				gl.RGB,
				gl.UNSIGNED_BYTE,
				bitmap,
			);
			gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
			gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
			gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
			gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
			gl.uniform1i(uniform("uHeight"), 0);
			loaded = true;
			onReady();
			wake();
		})
		.catch(onFail);

	return () => {
		cancelled = true;
		cancelAnimationFrame(frame);
		observer.disconnect();
		window.removeEventListener("pointermove", pointer);
	};
}
