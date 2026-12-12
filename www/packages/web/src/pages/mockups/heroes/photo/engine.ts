import { createProgram, createTexture, fillScreen } from "./gl";
import { fragment, vertex } from "./shader";

type Options = {
	canvas: HTMLCanvasElement;
	section: HTMLElement;
	colorUrl: string;
	depthUrl: string;
	focus: [number, number];
	still: boolean;
	onReady: () => void;
	onFail: () => void;
};

function load(url: string): Promise<HTMLImageElement> {
	const image = new Image();
	image.decoding = "async";
	image.src = url;
	return image.decode().then(() => image);
}

export function startHero(options: Options): () => void {
	const { canvas, section, still } = options;
	const gl = canvas.getContext("webgl", { antialias: false, alpha: false });
	if (!gl) {
		options.onFail();
		return () => {};
	}

	let stopped = false;
	let frame = 0;
	let visible = true;
	let draw = () => {};

	const schedule = () => {
		if (frame || stopped) return;
		frame = requestAnimationFrame(() => {
			frame = 0;
			draw();
		});
	};
	const onScroll = () => {
		if (visible && !still) schedule();
	};
	const resize = new ResizeObserver(schedule);
	const seen = new IntersectionObserver(([entry]) => {
		visible = entry?.isIntersecting ?? false;
		if (visible) schedule();
	});

	Promise.all([load(options.colorUrl), load(options.depthUrl)])
		.then(([color, depth]) => {
			if (stopped) return;
			const program = createProgram(gl, vertex, fragment);
			fillScreen(gl, program);
			createTexture(gl, 0, color);
			createTexture(gl, 1, depth);
			gl.uniform1i(gl.getUniformLocation(program, "uColor"), 0);
			gl.uniform1i(gl.getUniformLocation(program, "uDepth"), 1);
			gl.uniform2f(
				gl.getUniformLocation(program, "uImage"),
				color.naturalWidth,
				color.naturalHeight,
			);
			gl.uniform2f(gl.getUniformLocation(program, "uFocus"), ...options.focus);
			const view = gl.getUniformLocation(program, "uView");
			const scroll = gl.getUniformLocation(program, "uScroll");

			draw = () => {
				const ratio = Math.min(window.devicePixelRatio, 2);
				const width = Math.round(canvas.clientWidth * ratio);
				const height = Math.round(canvas.clientHeight * ratio);
				if (canvas.width !== width || canvas.height !== height) {
					canvas.width = width;
					canvas.height = height;
				}
				const rect = section.getBoundingClientRect();
				const progress = still
					? 0
					: Math.min(Math.max(-rect.top / rect.height, 0), 1);
				gl.viewport(0, 0, width, height);
				gl.uniform2f(view, width, height);
				gl.uniform1f(scroll, progress);
				gl.drawArrays(gl.TRIANGLES, 0, 3);
			};
			draw();
			options.onReady();
		})
		.catch((error: unknown) => {
			console.error(error);
			if (!stopped) options.onFail();
		});

	resize.observe(canvas);
	seen.observe(section);
	window.addEventListener("scroll", onScroll, { passive: true });

	return () => {
		stopped = true;
		cancelAnimationFrame(frame);
		resize.disconnect();
		seen.disconnect();
		window.removeEventListener("scroll", onScroll);
	};
}
