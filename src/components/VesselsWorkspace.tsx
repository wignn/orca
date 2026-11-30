import { lazy, Suspense, useState } from "react";

const VesselMap = lazy(() => import("./maritime/VesselMap"));

export function VesselsWorkspace() {
  return <>
  <VesselMap />
  </>;
}
