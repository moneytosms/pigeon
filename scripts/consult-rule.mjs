// Fixed, import-free numeric WebAssembly rule. Equivalent WAT:
// (module (func (export "check") (param i32 i32 i32) (result i32)
//   (select (i32.const 1)
//     (i32.mul (i32.const 2) (i32.and (i32.gt_u (local.get 0) (i32.const 0))
//                                    (i32.eqz (local.get 2))))
//     (local.get 1))))
// No user modules, imports, start function, loops, memory, or WASI. This
// constrains only the evaluator, not the host, test runner or any provider.
export function createRule() {
  const wasm = new WebAssembly.Module(Uint8Array.from([
    0,97,115,109,1,0,0,0,
    1,8,1,96,3,127,127,127,1,127,
    3,2,1,0,
    7,9,1,5,99,104,101,99,107,0,0,
    10,21,1,19,0,65,1,65,2,32,0,65,0,75,32,2,69,113,108,32,1,27,11,
  ]));
  if (WebAssembly.Module.imports(wasm).length) throw new Error("Unexpected capability");
  const { check } = new WebAssembly.Instance(wasm).exports;
  return (passed, failed, pending) => {
    if (![passed, failed, pending].every(n => Number.isSafeInteger(n) && n >= 0) ||
        passed + failed + pending > 10_000) throw new Error("Invalid counts");
    const code = check(passed, failed, pending);
    return ["Incomplete or no tests. Skipped, cancelled and TODO checks are unresolved.",
      "The recorded run had failing checks.", "All checks in that recorded run passed."][code];
  };
}
