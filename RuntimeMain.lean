import Biosim.CLI.Runtime

unsafe def main (args : List String) : IO Unit := do
  exitWithStatus (← runRuntime (← argsFromEnv args))
