// SPDX-License-Identifier: Apache-2.0
// Commit-graph lane assignment for a date-ordered commit list.
import type { Commit } from "../types";

export interface GraphRow {
  lane: number;
  /** Lanes active *before* this row (for drawing pass-through lines). */
  lanesBefore: (string | null)[];
  /** Lanes active *after* this row. */
  lanesAfter: (string | null)[];
  /** Lanes of this commit's parents after the row. */
  parentLanes: number[];
}

/**
 * Each lane holds the SHA it is waiting for. A commit takes the first lane
 * waiting for it (or a free lane); its first parent continues in that lane,
 * other parents get existing or new lanes.
 */
export function computeGraph(commits: Commit[]): GraphRow[] {
  let lanes: (string | null)[] = [];
  const rows: GraphRow[] = [];
  for (const c of commits) {
    const before = [...lanes];
    let lane = lanes.indexOf(c.sha);
    if (lane < 0) {
      lane = lanes.indexOf(null);
      if (lane < 0) {
        lane = lanes.length;
        lanes.push(null);
      }
    }
    // Other lanes waiting for this same commit merge here.
    lanes = lanes.map((s, i) => (s === c.sha && i !== lane ? null : s));
    const parentLanes: number[] = [];
    c.parents.forEach((p, idx) => {
      if (idx === 0) {
        lanes[lane] = p;
        parentLanes.push(lane);
        return;
      }
      let pl = lanes.indexOf(p);
      if (pl < 0) {
        pl = lanes.indexOf(null);
        if (pl < 0) {
          pl = lanes.length;
          lanes.push(p);
        } else lanes[pl] = p;
      }
      parentLanes.push(pl);
    });
    if (c.parents.length === 0) lanes[lane] = null;
    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
    rows.push({ lane, lanesBefore: before, lanesAfter: [...lanes], parentLanes });
  }
  return rows;
}

export const LANE_COLORS = ["#8B7BDA", "#48C9B0", "#E7B968", "#E36D78", "#6FA8DC", "#C48BD9", "#93C572"];
