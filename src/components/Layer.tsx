import type { ReactNode } from "react";
import { motion } from "motion/react";

/**
 * One view of an island. Every view has a fixed size and is centred inside the
 * (clipped) island, so the island's resize reveals content instead of reflowing it.
 */
export function Layer({ show, w, h, children }: { show: boolean; w: number; h: number; children: ReactNode }) {
  return (
    <motion.div
      className="layer"
      style={{ width: w, height: h, pointerEvents: show ? "auto" : "none" }}
      initial={false}
      animate={{ opacity: show ? 1 : 0, scale: show ? 1 : 0.96 }}
      transition={{ duration: show ? 0.2 : 0.1, delay: show ? 0.08 : 0 }}
      aria-hidden={!show}
    >
      {children}
    </motion.div>
  );
}
