import { motion, useIsPresent, useReducedMotion } from 'motion/react';
import type { ReactNode } from 'react';

interface Props {
  width: number;
  height: number;
  children: ReactNode;
}

/** Lay out a panel once at its final size. The moving outer mask reveals it;
 * labels, scroll areas and sidebar breakpoints don't reflow on every frame. */
export function IslandStage({ width, height, children }: Props) {
  const present = useIsPresent();
  const reduced = useReducedMotion();
  return (
    <motion.div
      className="absolute top-0 flex flex-col self-center"
      style={{ width, height }}
      inert={!present}
      initial={reduced ? false : { opacity: 0, y: -5 }}
      animate={{ opacity: 1, y: 0 }}
      transition={reduced ? { duration: 0 } : { duration: 0.19, delay: 0.035, ease: [0.2, 0.75, 0.25, 1] }}
      exit={{ opacity: 0, y: reduced ? 0 : -3, transition: { duration: reduced ? 0 : 0.085 } }}
    >
      {children}
    </motion.div>
  );
}
