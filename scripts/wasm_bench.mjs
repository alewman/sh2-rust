// SPDX-License-Identifier: MIT
// The browser's number: time the wasm32 build of the harness_speed workload under Node.
//
//   node scripts/wasm_bench.mjs target/wasm32-unknown-unknown/release/sh2.wasm [steps] [runs]
//
// Each run is a fresh harness (sh2_setup), then sh2_run(steps); the best of the runs, cache
// off and on. Node's V8 is the engine Chrome uses, so this stands in for the browser
// (a real page adds its own frame loop and rendering on top).
import { readFileSync } from "node:fs";
import { performance } from "node:perf_hooks";

const [path, stepsArg, runsArg] = process.argv.slice(2);
const steps = Number(stepsArg ?? 20000000);
const runs = Number(runsArg ?? 5);
const { instance } = await WebAssembly.instantiate(readFileSync(path), {});
const { sh2_setup, sh2_run } = instance.exports;
for (const cache of [0, 1]) {
  const rates = [];
  let clock = 0;
  for (let i = 0; i < runs; i++) {
    sh2_setup(cache);
    const t0 = performance.now();
    clock = sh2_run(steps);
    rates.push(steps / ((performance.now() - t0) / 1000));
  }
  rates.sort((a, b) => b - a);
  console.log(
    `wasm (node ${process.versions.node}, V8 ${process.versions.v8}): cache ${cache ? "on" : "off"}, ` +
      `${steps} steps x ${runs} runs: best ${Math.round(rates[0])} instructions/s ` +
      `(median ${Math.round(rates[Math.floor(rates.length / 2)])}); clock low bits ${clock >>> 0}`,
  );
}
