import {
	coverCrop,
	parallax,
	settledFrom,
} from "../../../../lib/depthParallax";
import { springConstants } from "../../../../lib/feels";
import { hexToRgb } from "../../../../utils/cssColor";
import { fragmentShader, vertexShader } from "./shader";

const cellCssPixels = 3;
const revealSeconds = 1.8;
const overscan = 1.09;
const pointerReach: [number, number] = [0.02, 0.012];
const scrollReach = 0.025;
const scrollLag = 0.3;
const { stiffness, damping } = springConstants("NUDGE");

export type DitherOptions = {
	imageUrl: string;
	depthUrl: string;
	focus: [number, number];
	ramp: string[];
	reduced: boolean;
	onReady: () => void;
	onFail: () => void;
};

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

function easeOut(x: number) {
	const t = Math.min(1, Math.max(0, x));
	return 1 - (1 - t) ** 3;
}

function loadImage(url: string) {
	const image = new Image();
	image.decoding = "async";
	image.src = url;
	return image.decode().then(() => image);
}

function upload(
	gl: WebGL2RenderingContext,
	unit: number,
	image: HTMLImageElement,
) {
	const texture = gl.createTexture();
	gl.activeTexture(gl.TEXTURE0 + unit);
	gl.bindTexture(gl.TEXTURE_2D, texture);
	gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
	gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
	gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.MIRRORED_REPEAT);
	gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.MIRRORED_REPEAT);
	gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, gl.RED, gl.UNSIGNED_BYTE, image);
}

export type DitherHandle = {
	stop: () => void;
	setRamp: (ramp: string[]) => void;
};

const idle: DitherHandle = { stop: () => {}, setRamp: () => {} };

export function startDither(
	canvas: HTMLCanvasElement,
	{ imageUrl, depthUrl, focus, ramp, reduced, onReady, onFail }: DitherOptions,
): DitherHandle {
	const context = canvas.getContext("webgl2", {
		alpha: false,
		antialias: false,
		powerPreference: "low-power",
	});
	if (!context) {
		onFail();
		return idle;
	}
	const gl: WebGL2RenderingContext = context;
	let program: WebGLProgram;
	try {
		program = link(gl);
	} catch {
		onFail();
		return idle;
	}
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
	const resolution = uniform("uResolution");
	const cropOrigin = uniform("uCropOrigin");
	const cropSize = uniform("uCropSize");
	const depthSize = uniform("uDepthSize");
	const reveal = uniform("uReveal");
	const shift = uniform("uParallaxShift");
	const push = uniform("uParallaxPush");
	const rampLocation = uniform("uRamp");
	gl.uniform3fv(
		rampLocation,
		ramp.flatMap((hex) => hexToRgb(hex)),
	);
	gl.uniform1i(uniform("uImage"), 0);
	gl.uniform1i(uniform("uDepth"), 1);
	gl.uniform1f(uniform("uEdgeRoom"), 0);

	const moves = !reduced;
	const target = [0, 0];
	const offset = [0, 0];
	const velocity = [0, 0];
	let scroll = 0;
	let picture: [number, number] = [1, 1];
	let disposed = false;
	let loaded = false;
	let visible = true;
	let revealAt = 0;
	let frame = 0;
	let lastAt = 0;

	const draw = (now: number) => {
		const ratio = Math.min(window.devicePixelRatio || 1, 2);
		const cellDevice = Math.max(1, Math.round(cellCssPixels * ratio));
		const area = canvas.parentElement ?? canvas;
		const width = Math.max(
			1,
			Math.ceil((area.clientWidth * ratio) / cellDevice),
		);
		const height = Math.max(
			1,
			Math.ceil((area.clientHeight * ratio) / cellDevice),
		);
		if (canvas.width !== width || canvas.height !== height) {
			canvas.width = width;
			canvas.height = height;
			canvas.style.width = `${(width * cellDevice) / ratio}px`;
			canvas.style.height = `${(height * cellDevice) / ratio}px`;
		}
		const revealed = reduced
			? 1
			: easeOut((now - revealAt) / 1000 / revealSeconds);
		const settled = reduced
			? 1
			: Math.min(1, (now - revealAt) / 1000 / parallax.settleSeconds);
		gl.viewport(0, 0, width, height);
		gl.uniform2f(resolution, width, height);
		const crop = coverCrop([width, height], picture, focus, overscan);
		gl.uniform2f(cropOrigin, crop.origin[0], crop.origin[1]);
		gl.uniform2f(cropSize, crop.size[0], crop.size[1]);
		gl.uniform1f(reveal, revealed);
		gl.uniform2f(
			shift,
			offset[0] ?? 0,
			(offset[1] ?? 0) - scroll * scrollReach,
		);
		gl.uniform1f(push, settledFrom(settled) * parallax.stepBackGrowth);
		gl.drawArrays(gl.TRIANGLES, 0, 3);
		return revealed < 1 || settled < 1;
	};

	const step = (seconds: number) => {
		let moving = false;
		for (const axis of [0, 1]) {
			const position = offset[axis] ?? 0;
			const speed = velocity[axis] ?? 0;
			const force =
				stiffness * ((target[axis] ?? 0) - position) - damping * speed;
			const nextSpeed = speed + force * seconds;
			velocity[axis] = nextSpeed;
			offset[axis] = position + nextSpeed * seconds;
			if (
				Math.abs(nextSpeed) > 1e-4 ||
				Math.abs((target[axis] ?? 0) - position) > 1e-4
			) {
				moving = true;
			}
		}
		return moving;
	};

	const tick = (now: number) => {
		frame = 0;
		const seconds = Math.min(0.05, (now - lastAt) / 1000);
		lastAt = now;
		const moving = step(seconds);
		const revealing = visible ? draw(now) : false;
		if (moving || revealing) frame = requestAnimationFrame(tick);
	};

	const wake = () => {
		if (!loaded || disposed || frame) return;
		lastAt = performance.now();
		frame = requestAnimationFrame(tick);
	};

	const onPointer = (event: PointerEvent) => {
		if (event.pointerType === "touch") return;
		target[0] = (event.clientX / window.innerWidth - 0.5) * 2 * pointerReach[0];
		target[1] =
			(event.clientY / window.innerHeight - 0.5) * 2 * pointerReach[1];
		wake();
	};
	const onLeave = () => {
		target[0] = 0;
		target[1] = 0;
		wake();
	};
	const onScroll = () => {
		const progress = Math.min(
			1,
			Math.max(0, window.scrollY / window.innerHeight),
		);
		scroll = progress;
		const ratio = window.devicePixelRatio || 1;
		const lag = Math.round(window.scrollY * scrollLag * ratio) / ratio;
		canvas.style.transform = `translate3d(0, ${lag}px, 0)`;
		wake();
	};

	Promise.all([loadImage(imageUrl), loadImage(depthUrl)])
		.then(([image, depth]) => {
			if (disposed) return;
			upload(gl, 0, image);
			upload(gl, 1, depth);
			picture = [image.naturalWidth, image.naturalHeight];
			gl.uniform2f(depthSize, depth.naturalWidth, depth.naturalHeight);
			loaded = true;
			onReady();
			revealAt = performance.now();
			if (moves) onScroll();
			if (reduced) {
				draw(revealAt);
				return;
			}
			wake();
		})
		.catch(() => {
			if (!disposed) onFail();
		});

	const resizer = new ResizeObserver(() => {
		if (loaded && !frame) draw(performance.now());
	});
	resizer.observe(canvas.parentElement ?? canvas);
	const watcher = new IntersectionObserver(([entry]) => {
		visible = entry?.isIntersecting ?? true;
		if (visible) wake();
	});
	watcher.observe(canvas);
	if (moves) {
		window.addEventListener("pointermove", onPointer, { passive: true });
		document.documentElement.addEventListener("pointerleave", onLeave);
	}
	if (moves) window.addEventListener("scroll", onScroll, { passive: true });

	const stop = () => {
		disposed = true;
		cancelAnimationFrame(frame);
		resizer.disconnect();
		watcher.disconnect();
		window.removeEventListener("pointermove", onPointer);
		document.documentElement.removeEventListener("pointerleave", onLeave);
		window.removeEventListener("scroll", onScroll);
	};

	const setRamp = (next: string[]) => {
		if (disposed) return;
		gl.uniform3fv(
			rampLocation,
			next.flatMap((hex) => hexToRgb(hex)),
		);
		if (loaded && !frame) draw(performance.now());
	};

	return { stop, setRamp };
}
