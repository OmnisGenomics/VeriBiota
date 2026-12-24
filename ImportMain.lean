import Biosim.CLI.ImportCommand

unsafe def main (args : List String) : IO Unit := do
  let code ← importCommand args
  if code != 0 then IO.Process.exit (UInt8.ofNat code.toNat)
