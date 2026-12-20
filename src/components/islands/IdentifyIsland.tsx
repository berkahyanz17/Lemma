import { motion } from "motion/react";
import { Layer } from "../Layer";
import { IdentifyDot, IdentifyResult, IdentifyText } from "../IdentifyPill";
import { ToolsPanel, type ToolsInfo } from "../ToolsPanel";
import { IDENTIFY_SIZE } from "../../lib/layout";
import type { IdentifyState } from "../../lib/types";

type IdentifyView = keyof typeof IDENTIFY_SIZE;
import type { Look } from "./look";

/** The Tools island: icon buttons (Identify first), a short text, or the match with its cover (and the Download? question). */
export function IdentifyIsland({ state, view, look, shown, setOver, onSetup, tools, onBring }: { state: IdentifyState; view: IdentifyView; look: Look; shown: boolean; setOver: (over: boolean) => void; onSetup: () => void; tools: ToolsInfo; onBring: () => void }) {
  return (
    <motion.div
      className={view === "mini" ? "pill small" : "pill"}
      initial={false}
      animate={look.animate}
      style={{ zIndex: look.zIndex, pointerEvents: shown ? "auto" : "none" }}
      transition={look.transition}
      onPointerEnter={() => setOver(true)}
      onPointerLeave={() => setOver(false)}
      onClick={view === "mini" ? onBring : undefined}
    >
      <Layer show={view === "tools"} w={IDENTIFY_SIZE.tools.w} h={IDENTIFY_SIZE.tools.h}>
        <ToolsPanel state={state} info={tools} />
      </Layer>
      <Layer show={view === "mini"} w={IDENTIFY_SIZE.mini.w} h={IDENTIFY_SIZE.mini.h}>
        <div className="tools-mini">
          <span onClick={(e) => e.stopPropagation()} style={{ display: "contents" }}>
            <IdentifyDot state={state} tip="" />
          </span>
          <div className="tools-mini-text">
            <span>Tools</span>
            <span className="tools-mini-sub">tap to open</span>
          </div>
        </div>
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
