import {
	coverCrop,
	depthParallaxGlsl,
	parallax,
} from "../../../../../lib/depthParallax";

const vertexShader = `#version 300 es
in vec2 aPosition;
void main() {
	gl_Position = vec4(aPosition, 0.0, 1.0);
}`;

const fragmentShader = `#version 300 es
precision highp float;

out vec4 outColor;

uniform sampler2D uImage;
uniform vec2 uResolution;
uniform vec3 uTint;
uniform float uTintAmount;
${depthParallaxGlsl}
void main() {
	vec2 screen = vec2(gl_FragCoord.x, uResolution.y - gl_FragCoord.y) / uResolution;
	vec2 uv = pictureAt(drawnFrom(screen, uResolution.x / uResolution.y));
	vec3 color = texture(uImage, uv).rgb;
	float lum = dot(color, vec3(0.299, 0.587, 0.114));
	vec3 tinted = mix(color, uTint * (0.25 + lum * 1.35), uTintAmount);
	float vignette = smoothstep(1.25, 0.35, length((screen - 0.5) * vec2(1.4, 1.0)));
	outColor = vec4(tinted * mix(0.5, 0.86, vignette), 1.0);
}`;

export type DepthWall = {
	setOffset: (offset: number) => void;
	setTint: (rgb: [number, number, number], amount: number) => void;
	stop: () => void;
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

function loadImage(url: string) {
	const image = new Image();
	image.decoding = "async";
	image.src = url;
	return image.decode().then(() => image);
}

export function startDepthWall(
	canvas: HTMLCanvasElement,
	{
		imageUrl,
		depthUrl,
		focus,
		onReady,
		onFail,
	}: {
		imageUrl: string;
		depthUrl: string;
		focus: [number, number];
		onReady: () => void;
		onFail: () => void;
	},
): DepthWall {
	const idle: DepthWall = {
		setOffset: () => {},
		setTint: () => {},
		stop: () => {},
	};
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
	const program = gl.createProgram();
	try {
		gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, vertexShader));
		gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, fragmentShader));
		gl.linkProgram(program);
		if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error();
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
	const shiftLocation = uniform("uParallaxShift");
	const tintLocation = uniform("uTint");
	const tintAmountLocation = uniform("uTintAmount");
	gl.uniform1f(uniform("uParallaxPush"), 0);
	gl.uniform1f(uniform("uEdgeRoom"), parallax.edgeRoom);
	gl.uniform1i(uniform("uImage"), 0);
	gl.uniform1i(uniform("uDepth"), 1);
	gl.uniform3f(tintLocation, 1, 1, 1);
	gl.uniform1f(tintAmountLocation, 0);

	let picture: [number, number] = [1, 1];
	let loaded = false;
	let disposed = false;
	let frame = 0;

	const draw = () => {
		frame = 0;
		if (!loaded || disposed) return;
		const ratio = Math.min(window.devicePixelRatio || 1, 2);
		const width = Math.max(1, Math.round(canvas.clientWidth * ratio));
		const height = Math.max(1, Math.round(canvas.clientHeight * ratio));
		if (canvas.width !== width || canvas.height !== height) {
			canvas.width = width;
			canvas.height = height;
		}
		gl.viewport(0, 0, width, height);
		gl.uniform2f(resolution, width, height);
		const crop = coverCrop([width, height], picture, focus);
		gl.uniform2f(cropOrigin, crop.origin[0], crop.origin[1]);
		gl.uniform2f(cropSize, crop.size[0], crop.size[1]);
		gl.drawArrays(gl.TRIANGLES, 0, 3);
	};
	const request = () => {
		if (!frame) frame = requestAnimationFrame(draw);
	};

	const upload = (
		unit: number,
		image: HTMLImageElement,
		format: "rgb" | "r",
	) => {
		const texture = gl.createTexture();
		gl.activeTexture(gl.TEXTURE0 + unit);
		gl.bindTexture(gl.TEXTURE_2D, texture);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
		if (format === "rgb") {
			gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB8, gl.RGB, gl.UNSIGNED_BYTE, image);
		} else {
			gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, gl.RED, gl.UNSIGNED_BYTE, image);
		}
	};

	Promise.all([loadImage(imageUrl), loadImage(depthUrl)])
		.then(([image, depth]) => {
			if (disposed) return;
			upload(0, image, "rgb");
			upload(1, depth, "r");
			picture = [image.naturalWidth, image.naturalHeight];
			gl.uniform2f(depthSize, depth.naturalWidth, depth.naturalHeight);
			loaded = true;
			draw();
			onReady();
		})
		.catch(() => {
			if (!disposed) onFail();
		});

	const resizer = new ResizeObserver(request);
	resizer.observe(canvas);

	return {
		setOffset(offset) {
			if (disposed) return;
			gl.uniform2f(shiftLocation, offset, 0);
			request();
		},
		setTint(rgb, amount) {
			if (disposed) return;
			gl.uniform3f(tintLocation, rgb[0], rgb[1], rgb[2]);
			gl.uniform1f(tintAmountLocation, amount);
			request();
		},
		stop() {
			disposed = true;
			cancelAnimationFrame(frame);
			resizer.disconnect();
			gl.getExtension("WEBGL_lose_context")?.loseContext();
		},
	};
}
