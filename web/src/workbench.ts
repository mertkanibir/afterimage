import type { State, Command } from './protocol'
export type Tab = 'Trace' | 'Assembly' | 'Source' | 'State'
export type Mode = 'Split' | 'Difference' | 'Active'
export interface Workbench {
  s: State
  signal: boolean
  tab: Tab
  setTab: (tab: Tab) => void
  mode: Mode
  setMode: (mode: Mode) => void
  live: boolean
  setLive: (v: boolean) => void
  go: (c: Command) => Promise<State | undefined>
  fail: (error: unknown) => void
  inspect: () => void
  running: boolean
  play: () => void
  step: (reverse?: boolean, single?: boolean) => void
  breaks: number[]
  setBreaks: (breaks: number[]) => void
  watch: number | undefined
  setWatch: (address?: number) => void
  openEdit: (
    type: 'register' | 'memory' | 'input',
    address: number,
    cursor?: number,
    value?: number,
  ) => void
  setBranches: () => void
  history: { title: string; replay: string }[]
}
