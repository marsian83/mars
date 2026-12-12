import {
	animate,
	motion,
	useMotionValue,
	useReducedMotion,
} from "motion/react";
import {
	type PointerEvent,
	type ReactNode,
	type RefObject,
	useEffect,
	useRef,
	useState,
} from "react";
import { spring } from "../../../../lib/feels";
import { cn } from "../../../../utils/cn";
import {
	releaseVelocity,
	restingPlace,
	type Sample,
	throwRules,
} from "./throw";

export function ThrowableWindow({
	room,
	place,
	active,
	layer,
	onRaise,
	onThrow,
	className,
	children,
}: {
	room: RefObject<HTMLDivElement | null>;
	place: { x: number; y: number };
	active: boolean;
	layer: number;
	onRaise: () => void;
	onThrow: () => void;
	className?: string;
	children: ReactNode;
}) {
	const reduced = useReducedMotion();
	const windowRef = useRef<HTMLDivElement>(null);
	const x = useMotionValue(0);
	const y = useMotionValue(0);
	const scale = useMotionValue(1);
	const originX = useMotionValue(0.5);
	const originY = useMotionValue(0.5);
	const grab = useRef<{ x: number; y: number } | null>(null);
	const samples = useRef<Sample[]>([]);
	const [lifted, setLifted] = useState(false);

	function roomSize() {
		const box = room.current;
		const self = windowRef.current;
		if (!box || !self) return { width: 0, height: 0 };
		return {
			width: box.clientWidth - self.offsetWidth,
			height: box.clientHeight - self.offsetHeight,
		};
	}

	const [placed, setPlaced] = useState(false);

	useEffect(() => {
		const { width, height } = roomSize();
		x.jump(place.x * width);
		y.jump(place.y * height);
		setPlaced(true);
	}, []);

	function down(event: PointerEvent<HTMLDivElement>) {
		if (event.button !== 0) return;
		event.currentTarget.setPointerCapture(event.pointerId);
		const bounds = event.currentTarget.getBoundingClientRect();
		originX.jump((event.clientX - bounds.left) / bounds.width);
		originY.jump((event.clientY - bounds.top) / bounds.height);
		x.stop();
		y.stop();
		grab.current = { x: event.clientX - x.get(), y: event.clientY - y.get() };
		samples.current = [{ at: event.timeStamp / 1000, x: x.get(), y: y.get() }];
		setLifted(true);
		onRaise();
		if (!reduced) animate(scale, throwRules.lift, spring("FIT"));
	}

	function move(event: PointerEvent<HTMLDivElement>) {
		if (!grab.current) return;
		x.jump(event.clientX - grab.current.x);
		y.jump(event.clientY - grab.current.y);
		samples.current.push({
			at: event.timeStamp / 1000,
			x: x.get(),
			y: y.get(),
		});
		if (samples.current.length > 24) samples.current.shift();
	}

	function up() {
		if (!grab.current) return;
		grab.current = null;
		setLifted(false);
		animate(scale, 1, spring("LEAVE"));
		const velocity = releaseVelocity(samples.current);
		const speed = Math.hypot(velocity.x, velocity.y);
		const room = roomSize();
		const target =
			speed < throwRules.throwSpeed
				? restingPlace({ x: x.get(), y: y.get() }, { x: 0, y: 0 }, room)
				: restingPlace({ x: x.get(), y: y.get() }, velocity, room);
		if (speed >= throwRules.throwSpeed) onThrow();
		animate(x, target.x, { ...spring("THROW"), velocity: velocity.x });
		animate(y, target.y, { ...spring("THROW"), velocity: velocity.y });
	}

	return (
		<motion.div
			ref={windowRef}
			style={{ x, y, scale, originX, originY, zIndex: layer }}
			data-placed={placed || undefined}
			data-active={active || undefined}
			data-lifted={lifted || undefined}
			onPointerDown={down}
			onPointerMove={move}
			onPointerUp={up}
			onPointerCancel={up}
			className={cn(
				"squircle absolute top-0 left-0 opacity-0 data-placed:opacity-100 cursor-grab touch-none overflow-hidden rounded-window bg-glass ring-[1.5px] ring-white/14 backdrop-blur-2xl select-none ring-inset",
				"shadow-[0_12px_36px_rgb(0_0_0/0.22),0_1px_3px_rgb(0_0_0/0.14)] transition-[box-shadow] duration-200",
				"data-active:ring-sky/70 data-lifted:cursor-grabbing data-lifted:shadow-[0_28px_60px_rgb(0_0_0/0.42),0_4px_12px_rgb(0_0_0/0.2)]",
				className,
			)}
		>
			{children}
		</motion.div>
	);
}
