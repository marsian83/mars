import { useReducedMotion } from "motion/react";
import {
	type KeyboardEvent,
	type PointerEvent,
	useEffect,
	useRef,
	useState,
} from "react";
import wallpaperUrl from "../../../../../assets/images/wallpaper.webp";
import depthUrl from "../../../../../assets/images/wallpaper-depth.webp";
import { MarsMark } from "../../../../../brand/MarsMark";
import { nudgedBy, parallax } from "../../../../../lib/depthParallax";
import { useScheme } from "../../../../../lib/palette";
import { marsScheme } from "../../../../../lib/schemes";
import { Icon } from "../../../../../ui/Icon";
import { hexToRgb } from "../../../../../utils/cssColor";
import { springValue } from "../../../../../utils/springValue";
import { useBrowserValue } from "../../../../../utils/useBrowserValue";
import { Stage, StageHint } from "../Chapter";
import { type DepthWall, startDepthWall } from "./depthWall";
import { Workspace, workspaces } from "./workspaces";

const count = workspaces.length;
const rubber = 0.3;
const speedWindowMs = 80;
const wheelEndMs = 90;
const dotStep = 14;
const flickSpeed = 0.4;

type Sample = { at: number; position: number };

function barClock() {
	const now = new Date();
	const part = (options: Intl.DateTimeFormatOptions) =>
		new Intl.DateTimeFormat("en-GB", options).format(now);
	return `${part({ weekday: "short" })} ${part({ day: "numeric" })} ${part({ month: "short" })} ${part({ hour: "2-digit", minute: "2-digit", hour12: false })}`;
}

export function WorkspaceSwipe() {
	const reduced = Boolean(useReducedMotion());
	const scheme = useScheme();
	const stageRef = useRef<HTMLDivElement>(null);
	const canvasRef = useRef<HTMLCanvasElement>(null);
	const trackRef = useRef<HTMLDivElement>(null);
	const pillRef = useRef<HTMLSpanElement>(null);
	const wall = useRef<DepthWall | null>(null);
	const [near, setNear] = useState(false);
	const [wallState, setWallState] = useState<"loading" | "ready" | "failed">(
		"loading",
	);
	const [active, setActive] = useState(0);
	const [touched, setTouched] = useState(false);
	const clock = useBrowserValue(barClock, "");

	const motion = useRef({
		page: springValue("PAGE"),
		across: springValue("TRACK"),
		depthMotion: "rest" as "rest" | "swipe" | "nudge",
		nudgeSide: 0,
		nudgeAt: 0,
		lead: springValue("LEAD"),
		trail: springValue("TRAIL"),
		anchor: 0,
		holding: false,
		raw: 0,
		samples: [] as Sample[],
		frame: 0,
		lastAt: 0,
		wheelTimer: 0,
		grab: null as { x: number; y: number; axis: "x" | "y" | null } | null,
	});

	useEffect(() => {
		const stage = stageRef.current;
		if (!stage) return;
		const watcher = new IntersectionObserver(
			([entry]) => {
				if (entry?.isIntersecting) {
					setNear(true);
					watcher.disconnect();
				}
			},
			{ rootMargin: "600px 0px" },
		);
		watcher.observe(stage);
		return () => watcher.disconnect();
	}, []);

	useEffect(() => {
		const canvas = canvasRef.current;
		if (!near || !canvas) return;
		const started = startDepthWall(canvas, {
			imageUrl: wallpaperUrl,
			depthUrl,
			focus: [0.42, 0.5],
			onReady: () => setWallState("ready"),
			onFail: () => setWallState("failed"),
		});
		wall.current = started;
		return () => {
			started.stop();
			wall.current = null;
		};
	}, [near]);

	useEffect(() => {
		const recolour = scheme.id !== marsScheme.id;
		wall.current?.setTint(hexToRgb(scheme.accent), recolour ? 0.82 : 0);
	}, [scheme, wallState]);

	const width = () => trackRef.current?.parentElement?.clientWidth ?? 1;

	const render = () => {
		const state = motion.current;
		const track = trackRef.current;
		if (track) {
			track.style.transform = `translate3d(${-state.page.value * width()}px,0,0)`;
		}
		const pill = pillRef.current;
		if (pill) {
			const from = Math.min(state.lead.value, state.trail.value);
			const span = Math.abs(state.lead.value - state.trail.value);
			pill.style.transform = `translate3d(${from * dotStep}px,0,0)`;
			pill.style.width = `${6 + 14 + span * dotStep}px`;
		}
		wall.current?.setOffset(reduced ? 0 : state.across.value * parallax.reach);
	};

	const tick = (now: number) => {
		const state = motion.current;
		state.frame = 0;
		const seconds = Math.min(0.05, (now - state.lastAt) / 1000);
		state.lastAt = now;
		if (state.depthMotion === "nudge") advanceNudge(seconds);
		const springs = [state.lead, state.trail, state.across];
		if (!state.holding) springs.push(state.page);
		for (const spring of springs) spring.step(seconds);
		render();
		const moving = springs.some((spring) => !spring.resting());
		const nudging = state.depthMotion === "nudge";
		if (moving || nudging || state.holding) {
			state.frame = requestAnimationFrame(tick);
		} else {
			for (const spring of springs) {
				spring.value = spring.target;
				spring.speed = 0;
			}
			state.depthMotion = "rest";
			render();
		}
	};

	const advanceNudge = (seconds: number) => {
		const state = motion.current;
		state.nudgeAt = Math.min(
			1,
			state.nudgeAt + seconds / parallax.nudgeSeconds,
		);
		if (state.nudgeAt === 1) {
			state.across.target = 0;
			state.depthMotion = "rest";
			return;
		}
		state.across.target =
			state.nudgeSide * parallax.nudgeSize * nudgedBy(state.nudgeAt);
	};

	const nudge = (direction: number) => {
		const state = motion.current;
		if (reduced || direction === 0 || state.depthMotion === "swipe") return;
		state.across.feel("TRACK");
		state.nudgeSide = -direction;
		state.nudgeAt = 0;
		state.depthMotion = "nudge";
	};

	const wake = () => {
		const state = motion.current;
		if (reduced) {
			for (const spring of [
				state.page,
				state.lead,
				state.trail,
				state.across,
			]) {
				spring.value = spring.target;
				spring.speed = 0;
			}
			render();
			return;
		}
		if (state.frame) return;
		state.lastAt = performance.now();
		state.frame = requestAnimationFrame(tick);
	};

	useEffect(() => {
		const onResize = () => render();
		window.addEventListener("resize", onResize);
		return () => {
			window.removeEventListener("resize", onResize);
			cancelAnimationFrame(motion.current.frame);
			window.clearTimeout(motion.current.wheelTimer);
		};
	}, []);

	const goTo = (index: number, speed = 0) => {
		const state = motion.current;
		const target = Math.max(0, Math.min(count - 1, index));
		if (state.depthMotion !== "swipe") nudge(Math.sign(target - state.anchor));
		state.page.target = target;
		state.page.speed = speed;
		state.lead.target = target;
		state.trail.target = target;
		state.anchor = target;
		setActive(target);
		wake();
	};

	const hold = (raw: number) => {
		const state = motion.current;
		state.raw = raw;
		const edge = Math.max(0, Math.min(count - 1, raw));
		const shown = edge + (raw - edge) * rubber;
		state.page.value = shown;
		state.page.speed = 0;
		state.across.target = -(shown - state.anchor);
		const nearest = Math.round(Math.max(0, Math.min(count - 1, shown)));
		state.lead.target = nearest;
		state.trail.target = nearest;
		const now = performance.now();
		state.samples.push({ at: now, position: shown });
		state.samples = state.samples.filter((s) => now - s.at <= speedWindowMs);
		if (!touched) setTouched(true);
		wake();
	};

	const begin = () => {
		const state = motion.current;
		state.holding = true;
		state.depthMotion = "swipe";
		state.across.feel("TRACK");
		state.anchor = Math.round(state.page.target);
		state.raw = state.page.value;
		state.samples = [];
		wake();
	};

	const release = () => {
		const state = motion.current;
		if (!state.holding) return;
		state.holding = false;
		state.across.feel("SLIDE");
		state.across.target = 0;
		const now = performance.now();
		const recent = [
			...state.samples.filter((sample) => now - sample.at <= speedWindowMs),
			{ at: now, position: state.page.value },
		];
		const first = recent[0];
		const last = recent.at(-1);
		const speed =
			first && last && last.at > first.at
				? ((last.position - first.position) / (last.at - first.at)) * 1000
				: 0;
		const settle = Math.round(state.page.value - state.anchor);
		const step =
			Math.abs(speed) > flickSpeed
				? Math.sign(speed)
				: Math.max(-1, Math.min(1, settle));
		goTo(state.anchor + step, speed);
	};

	const down = (event: PointerEvent<HTMLDivElement>) => {
		if (event.button !== 0) return;
		const state = motion.current;
		state.grab = { x: event.clientX, y: event.clientY, axis: null };
	};

	const move = (event: PointerEvent<HTMLDivElement>) => {
		const state = motion.current;
		const grab = state.grab;
		if (!grab) return;
		const dx = event.clientX - grab.x;
		const dy = event.clientY - grab.y;
		if (!grab.axis) {
			if (Math.hypot(dx, dy) < 6) return;
			grab.axis = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
			if (grab.axis === "y") {
				state.grab = null;
				return;
			}
			event.currentTarget.setPointerCapture(event.pointerId);
			begin();
		}
		hold(state.anchor - (event.clientX - grab.x) / width());
	};

	const up = () => {
		motion.current.grab = null;
		release();
	};

	useEffect(() => {
		const stage = stageRef.current;
		if (!stage) return;
		const onWheel = (event: WheelEvent) => {
			if (Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
			event.preventDefault();
			const state = motion.current;
			if (!state.holding) begin();
			hold(state.raw + event.deltaX / width());
			window.clearTimeout(state.wheelTimer);
			state.wheelTimer = window.setTimeout(release, wheelEndMs);
		};
		stage.addEventListener("wheel", onWheel, { passive: false });
		return () => stage.removeEventListener("wheel", onWheel);
	}, [touched]);

	const key = (event: KeyboardEvent<HTMLFieldSetElement>) => {
		if (event.key === "ArrowRight") goTo(motion.current.anchor + 1);
		else if (event.key === "ArrowLeft") goTo(motion.current.anchor - 1);
		else return;
		event.preventDefault();
		if (!touched) setTouched(true);
	};

	return (
		<Stage className="@container select-none">
			<div
				ref={stageRef}
				onPointerDown={down}
				onPointerMove={move}
				onPointerUp={up}
				onPointerCancel={up}
				className="absolute inset-0 cursor-grab touch-pan-y outline-none active:cursor-grabbing"
			>
				<div className="absolute inset-0 bg-[radial-gradient(120%_90%_at_45%_35%,var(--color-ground-deep),var(--color-space)_70%)]" />
				<canvas
					ref={canvasRef}
					aria-hidden
					className="absolute inset-0 size-full transition-opacity duration-300"
					style={{ opacity: wallState === "ready" ? 1 : 0 }}
				/>
				<div className="absolute inset-x-0 top-14 bottom-0 overflow-hidden">
					<div
						ref={trackRef}
						className="flex h-full will-change-transform"
						style={{ width: `${count * 100}%` }}
					>
						{workspaces.map((workspace) => (
							<Workspace key={workspace.id} workspace={workspace} />
						))}
					</div>
				</div>
				<div className="squircle absolute inset-x-3 top-3 z-10 flex h-9 items-center gap-3 rounded-[10px] bg-glass px-3 ring-1 ring-dust/10 backdrop-blur-2xl ring-inset">
					<MarsMark size={16} />
					<fieldset
						onKeyDown={key}
						className="relative flex items-center"
						aria-label={`Workspace ${active + 1} of ${count}. Use the arrow keys to move.`}
					>
						{workspaces.map((workspace, index) => (
							<button
								key={workspace.id}
								type="button"
								aria-label={`Workspace ${index + 1}`}
								aria-current={index === active}
								onPointerDown={(event) => event.stopPropagation()}
								onClick={() => {
									goTo(index);
									if (!touched) setTouched(true);
								}}
								className="relative flex h-6 items-center justify-center"
								style={{ width: dotStep }}
							>
								<span className="size-1.5 rounded-full bg-dust/35" />
							</button>
						))}
						<span
							ref={pillRef}
							aria-hidden
							className="pointer-events-none absolute left-[-3px] h-1.5 w-5 rounded-full bg-sky"
						/>
					</fieldset>
					<span className="absolute left-1/2 -translate-x-1/2 text-[0.75rem] font-medium text-dust tabular-nums">
						{clock}
					</span>
				</div>
				{touched ? null : (
					<StageHint>
						<Icon name="grab" size={15} className="text-sky" />
						Drag sideways
					</StageHint>
				)}
			</div>
		</Stage>
	);
}
