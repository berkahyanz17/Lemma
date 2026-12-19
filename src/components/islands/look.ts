import type { Transition } from "motion/react";

/** How one island looks right now: where it is, how big, and how it gets there. */
export interface Look {
  animate: {
    x: number;
    y: number;
    width: number;
    height: number;
    borderRadius: number;
    scale: number;
    rotate: number;
    opacity: number;
  };
  zIndex: number;
  transition: Transition;
}
