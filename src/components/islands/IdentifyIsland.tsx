import { motion } from "motion/react";
import { Layer } from "../Layer";
import { IdentifyDot, IdentifyResult, IdentifyText } from "../IdentifyPill";
import { IDENTIFY_SIZE } from "../../lib/layout";
import type { IdentifyState } from "../../lib/types";

type IdentifyView = keyof typeof IDENTIFY_SIZE;
import type { Look } from "./look";

/** The Identify island: a round button, a short text, or the match with its cover (and the Download? question). */
export function IdentifyIsland({ state, view, look, shown, setOver, onSetup }: { state: IdentifyState; view: IdentifyView; look: Look; shown: boolean; setOver: (over: boolean) => void; onSetup: () => void }) {
  return (
    <motion.div
      className="pill"
      initial={false}
      animate={look.animate}
      style={{ zIndex: look.zIndex, pointerEvents: shown ? "auto" : "none" }}
      transition={look.transition}
      onPointerEnter={() => setOver(true)}
      onPointerLeave={() => setOver(false)}
    >
      <Layer show={view === "dot"} w={IDENTIFY_SIZE.dot.w} h={IDENTIFY_SIZE.dot.h}>
        <IdentifyDot state={state} />
      </Layer>
      <Layer show={view === "text"} w={IDENTIFY_SIZE.text.w} h={IDENTIFY_SIZE.text.h}>
        <IdentifyText state={state} onSetup={onSetup} />
      </Layer>
      <Layer show={view === "result"} w={IDENTIFY_SIZE.result.w} h={IDENTIFY_SIZE.result.h}>
        {view === "result" && <IdentifyResult state={state} />}
      </Layer>
      <Layer show={view === "question"} w={IDENTIFY_SIZE.question.w} h={IDENTIFY_SIZE.question.h}>
        {view === "question" && <IdentifyResult state={state} />}
      </Layer>
    </motion.div>
  );
}
