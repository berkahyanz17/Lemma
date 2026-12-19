import { motion } from "motion/react";
import { appLabel, Art } from "../parts";
import { Layer } from "../Layer";
import { SIZE } from "../../lib/layout";
import { isWebPlayer, LEMON } from "../../lib/web";
import type { Other } from "../../lib/types";
import type { Look } from "./look";

/** A small island for another player that is playing: click it to show that player. */
export function OtherIsland({ o, look, shown, setOver, onPick }: { o: Other; look: Look; shown: boolean; setOver: (over: boolean) => void; onPick: () => void }) {
  return (
    <motion.div
      className="pill small"
      initial={false}
      animate={look.animate}
      style={{ zIndex: look.zIndex, pointerEvents: shown ? "auto" : "none" }}
      transition={look.transition}
      onPointerEnter={() => setOver(true)}
      onPointerLeave={() => setOver(false)}
      onClick={onPick}
      title={`${o.title}${o.artist ? " - " + o.artist : ""}: click to show this player`}
    >
      <Layer show w={SIZE.mini.w} h={SIZE.mini.h}>
        <div className="row mini">
          <Art src={isWebPlayer(o.app) ? LEMON : o.art} size={40} radius={12} />
          <div className="meta">
            <div className="title">{o.title}</div>
            <div className="artist">{o.artist || appLabel(o.app)}</div>
          </div>
        </div>
      </Layer>
    </motion.div>
  );
}
