import { registerIndicator } from "klinecharts";
import { getState } from "../store";
import { getCachedKronosRollout, useKronosStore } from "./kronos-client";

let registered = false;

export function registerKronosIndicator(): void {
  if (registered) return;
  registered = true;
  registerIndicator({
    name: "KRONOS",
    shortName: "Kronos forecast",
    series: "price",
    precision: 2,
    figures: [
      { key: "q50", title: "Median: ", type: "line", styles: () => ({ color: "transparent" }) },
      { key: "q10", title: "Lower: ", type: "line", styles: () => ({ color: "transparent" }) },
      { key: "q90", title: "Upper: ", type: "line", styles: () => ({ color: "transparent" }) },
    ],
    shouldUpdate: () => ({ calc: true, draw: true }),
    calc: (dataList) => {
      const { symbol, tf } = getState();
      const timeframe = tf === "60" ? "1h" : `${tf}m`;
      const steps = symbol ? getCachedKronosRollout({ symbol, timeframe }, dataList, 12) : [];
      const tail = steps.at(-1);
      return dataList.map((_, index) => index === dataList.length - 1 && tail
        ? { q50: tail.q50, q10: Math.min(...steps.map((step) => step.q10)), q90: Math.max(...steps.map((step) => step.q90)) }
        : {});
    },
    draw: ({ ctx, chart, bounding, xAxis, yAxis }) => {
      const { symbol, tf } = getState();
      const timeframe = tf === "60" ? "1h" : `${tf}m`;
      const bars = chart.getDataList();
      const steps = symbol ? getCachedKronosRollout({ symbol, timeframe }, bars, 12) : [];
      if (!steps.length || !bars.length) return true;
      const interval = tf === "60" ? 3_600_000 : Number(tf) * 60_000;
      const last = bars[bars.length - 1];
      const origin = useKronosStore.getState().originClose || last.close;
      const startIndex = bars.length - 1 + (steps[0].timestamp - interval - last.timestamp) / interval;
      const x0 = xAxis.convertToPixel(startIndex);
      const y0 = yAxis.convertToPixel(origin);
      const points = steps.map((step) => ({
        x: xAxis.convertToPixel(startIndex + 1 + (step.timestamp - steps[0].timestamp) / interval),
        mid: yAxis.convertToPixel(step.q50),
        low: yAxis.convertToPixel(step.q10),
        high: yAxis.convertToPixel(step.q90),
      }));
      ctx.save();
      ctx.beginPath();
      ctx.moveTo(x0, y0);
      for (const point of points) ctx.lineTo(point.x, point.high);
      for (const point of [...points].reverse()) ctx.lineTo(point.x, point.low);
      ctx.closePath();
      ctx.fillStyle = "rgba(255, 158, 50, 0.16)";
      ctx.fill();
      ctx.beginPath();
      ctx.moveTo(x0, y0);
      for (const point of points) ctx.lineTo(point.x, point.mid);
      ctx.strokeStyle = "#ff9e32";
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.beginPath();
      ctx.setLineDash([5, 4]);
      ctx.moveTo(x0, 0);
      ctx.lineTo(x0, bounding.height);
      ctx.strokeStyle = "#f26d6d";
      ctx.stroke();
      ctx.restore();
      return true;
    },
  });
}
