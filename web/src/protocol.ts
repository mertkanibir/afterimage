// Every cursor is a count of committed events. Event n is inspected at cursor n - 1.
export type Guest = 'Eclipse' | 'Orbit' | 'Signal' | 'Custom' | 'ELF'
export type Edit =
  { reg: number; value: number } | { addr: number; size: 1 | 2 | 4; value: number } | { input: number }
export type Command =
  | { op: 'load'; guest: Guest; source?: string; bytes?: number[] }
  | { op: 'inspect'; x: number; y: number; branch?: number; live?: boolean }
  | { op: 'sample'; index: number; branch?: number }
  | { op: 'trace'; id: number } // prepend this event and its immediate deps; seek before
  | { op: 'seek'; cursor: number; sync?: boolean; peer?: number }
  | {
      op: 'run'
      count?: number
      reverse?: boolean
      breakpoints?: number[]
      watch?: number
      sync?: boolean
    }
  | { op: 'fork'; edit: Edit; cursor?: number; name?: string; run?: boolean } // default current cursor, run to matching marker
  | { op: 'switch'; branch: number }
  | { op: 'rename'; branch: number; name: string }
  | { op: 'compare'; branch: number | null } // secondary vs active
  | { op: 'memory'; addr: number }
  | { op: 'previous'; addr: number }
  | { op: 'import'; replay: string }
  | { op: 'breakpoints'; pcs: number[] }
  | { op: 'source'; line: number }
  | { op: 'disassemble'; pc: number | null }
  | { op: 'export' }
  | { op: 'reset' } // return to latest complete original frame
export interface Instruction {
  pc: number
  word: number
  asm: string
  line: number | null
  source: string
  symbol: string | null
}
export interface Trace extends Instruction {
  id: number
  uid: number
  nextPc: number
  rs1: number | null
  rs2: number | null
  rd: number | null
  v1: number
  v2: number
  before: number
  after: number
  mem: { addr: number; size: number; write: boolean; before: number; after: number } | null
  deps: { label: string; id: number }[]
  explanation: string
}
export interface Hint {
  x: number
  y: number
  sample: number
  reg: number
  value: number
  was: number
  cursor: number
  title: string
  description: string
}
export interface Divergence {
  edit_a: number | null
  result_a: number | null
  control_a: number | null
  output_a: number | null
  unmatched_output_branch: number | null
  unmatched_output_event: number | null
  frame_event_a: number | null
  frame_event_b: number | null
  sample_event_a: number | null
  sample_event_b: number | null
  shared: number
  edit: number | null
  result: number | null
  control: number | null
  output: number | null
  sample: number | null
  frame: number | null
  control_pc: number | null
  result_pc: number | null
}
export interface State {
  limit: boolean
  guest: Guest
  source: string
  image: string
  hash: string
  hint: Hint | null
  branch: number
  branches: {
    id: number
    name: string
    parent: number | null
    fork: number
    len: number
    cursor: number
    reference: number
    edit: { Reg: [number, number] } | { Mem: [number, number, number] } | { Input: number } | null
  }[]
  cursor: number
  start: number
  len: number
  retired: number
  pc: number
  status: string
  regs: number[]
  frame: Uint8ClampedArray // current machine
  reference: Uint8ClampedArray // retained output BEFORE pixel jump, active branch
  samples: number[] // retained signed 16 bit
  selection: {
    x: number
    y: number
    sample: number | null
    writers: number[]
    lanes: (number | null)[]
  } | null
  trace: Trace[] // selected, then guided data path; trace[0] is preview on load
  disassemblyPc: number | null
  regWriters: (number | null)[]
  focus: number | null
  instructions: Instruction[] // window around PC
  memory: { addr: number; bytes: number[] }
  last: Trace | null // event at current cursor
  breakEvents: number[]
  markers: number[]
  activity: number[] // marker event ids + histogram of stores
  compare: null | {
    branch: number
    last: Trace | null
    markers: number[]
    activity: number[]
    matched: boolean
    pc: number
    frame: Uint8ClampedArray
    samples: number[]
    regs: number[]
    cursor: number
    mask: Uint8ClampedArray
    changed: number
    divergence: Divergence
    writers: number[]
    lanes: (number | null)[]
  }
  replay?: string // returned on export
}
