export type Asset = {
  id: number
  name: string
  series: number
  version: number
  mime: string
  size: number
  hash: string
  original_hash?: string
  folder_key?: string
  origin: "sample" | "note" | "import" | "output"
  favorite: 0 | 1
  excerpt: string | null
  created: number
  space?: string | null
}
export type NodeRef = { id: number; x: number; y: number; group?: number }
export type Scene = { nodes: NodeRef[]; x: number; y: number; zoom: number }
export type Board = { id: number; name: string; scene: Scene; revision: number; default_task_mode: TaskMode; space?: string | null }
export type Kind = "brief" | "poster" | "inspect" | "todo"
export type AtomKind = "term" | "metric" | "rule" | "process" | "faq" | "action" | "capability"
export type AtomDraft = {
  name: string
  kind: AtomKind
  body: string
  aliases: string[]
  source: number
  quote: string
  previous: number | null
  requires: number | null
}
export type Atom = AtomDraft & {
  id: number
  board: number
  version: number
  state: "candidate" | "active" | "rejected" | "superseded" | "retired"
  fresh: 0 | 1
  uses: number
  created: number
  reviewed: number | null
}
export type Job = {
  plugin?: ToolBinding | null
  id: number
  kind: Kind
  board: number
  inputs: number[]
  atoms: number[]
  title: string
  output: number | null
  state: "accepted" | "pending" | "rejected"
  after: number | null
  created: number
}
// Inclusive line numbers in the selected immutable version. Other inputs are reference only.
export type EditRange = { id: number; start: number; end: number }
export type ProbeValue = string | number | boolean | null
export type Probe = { file: number; symbol: string; args: ProbeValue[]; expected: ProbeValue }
export type ProbeReport = {
  environment: string
  digest: string
  baseline: string
  build: string
  results: { before: string; actual: string; expected: string; passed: boolean }[]
}
export type CodeDraft = { goal: string; required: string[]; retries: number; cases?: Probe[] }
export type ChiefDraft = CodeDraft & { max_chars: number }
type TaskSelection = {
  key: string
  board: number
  revision: number
  inputs: number[]
  atoms: number[]
}
export type ChiefTask = ChiefDraft & TaskSelection
export type CodeTask = CodeDraft & TaskSelection & { max_chars?: never }
export type ChiefRun = {
  task: CodeDraft & TaskSelection & { max_chars: number | null }
  coding: boolean
  targets: EditRange[]
  mode_task: number | null
  created: number
  job: number | null
  placed: 0 | 1
  state: "running" | "stopping" | "failed" | "cancelled" | "delivered" | "rejected" | "interrupted"
  progress: {
    stage?: "planning" | "executing" | "testing" | "reviewing" | "repairing" | "deciding" | "stopped"
    plan?: string
    high?: string
    low?: string
    reason?: string
    round?: number
    calls?: number
    advice?: string
    history?: {
      round: number
      chars: number
      tests: string
      executed: number
      failures: number
      disposition: string
      verification?: ProbeReport
      items: {
        criterion: string
        passed: boolean
        validated: boolean
        measured: string
        reason: string
      }[]
    }[]
  }
}
export type TaskMode = "work" | "coding"
export type ModeAction = "report" | "review" | "patch" | "verified_patch"
export type ModeDraft = {
  key: string
  board: number
  revision: number
  task_mode: TaskMode
  action: ModeAction
  title: string
  inputs: number[]
  atoms: number[]
  after: number | null
}
export type ModeOutcome = "pending" | "partial" | "blocked" | "accepted" | "rejected" | "revoked" | "stale"
export type ModePreview = {
  digest: string
  inputs: number[]
  profile_revision: number
  covered: number
  total: number
  added: number
  removed: number
  hash: string
  name: string
  outcome: ModeOutcome
}
export type ModeTask = ModeDraft & Omit<ModePreview, "digest"> & {
  id: number
  board_revision: number
  output: number
  created: number
}
export type ToolBinding = {
  tool: string
  package: string
  revision: string
  scope: string
  board: number
  board_revision: number
  task_mode: TaskMode
}
export type ToolHit = { name: string; description: string; version: string; binding: ToolBinding }
export type ToolDetails = {
  binding: ToolBinding
  input: Record<string, unknown>
  output: Record<string, unknown>
  permissions: string[]
  guide: string
}
export type ModelSource="bundled"|"installed"|"off"
export type ModelPack={source:ModelSource; bundled:boolean; installed:boolean; blocked:boolean}
export type PluginRegistry = {
  revision: string
  items: {
    enabled: boolean
    card: {
      id: string
      name: string
      description: string
      version: string
      modes: TaskMode[]
      runtime: "wasm" | "declarative"
      view: { view: "selection_report" | "poster"; action: string; scope: string }
    }
  }[]
}
export type ChiefDelta = {
  modelsReady?: boolean
  modelPack?: ModelPack
  revision: string
  run: ChiefRun | null
  job?: Job
  mode?: ModeTask
  board?: Board
  asset?: Asset
}
export type Snapshot = {
  plugins: PluginRegistry
  mode_tasks: ModeTask[]
  mode_preview?: ModePreview
  runs: ChiefRun[]
  modelsReady: boolean
  modelPack: ModelPack
  assets: Asset[]
  boards: Board[]
  jobs: Job[]
  atoms: Atom[]
  inspect: boolean
  result: number | null
}
export type Command =
  | { op: "mode_default"; board: number; revision: number; task_mode: TaskMode }
  | { op: "mode_preview"; draft: ModeDraft }
  | { op: "mode_submit"; draft: ModeDraft; digest: string }
  | { op: "mode_decide"; id: number; revision: number; decision: "accept" | "reject" | "revoke" }
  | { op: "state" }
  | { op: "chief_start"; task: ChiefTask }
  | { op: "code_start"; task: CodeTask }
  | { op: "project_start"; task: CodeTask; targets: EditRange[] }
  | { op: "chief_hold"; key: string; paused: boolean }
  | { op: "chief_cancel"; key: string }
  | { op: "propose"; board: number; draft: AtomDraft }
  | { op: "review_atom"; board: number; id: number; decision: "approve" | "reject" | "retire" }
  | { op: "board"; name: string; space?: string }
  | { op: "rename"; board: number; name: string }
  | { op: "delete_board"; board: number; revision: number }
  | { op: "save"; board: number; revision: number; scene: Scene }
  | { op: "favorite"; id: number; value: boolean }
  | { op: "note"; name: string; text: string; previous?: number; space?: string }
  | {
      op: "run"
      key: string
      title: string
      kind: Kind
      board: number
      revision: number
      inputs: number[]
      atoms?: number[]
      after?: number
    }
  | { op: "decide"; id: number; accept: boolean }
  | { op: "plugin_configure"; id: string; enabled: boolean; expected_revision: string }
  | { op: "inspect_selection" | "poster_selection"; key: string; binding: ToolBinding; title: string; inputs: number[] }
export type IndexInfo = {
  session: string
  board: number
  name: string
  count: number
  bytes: number
  skipped: number
  limited: boolean
}
export type IndexHit = {
  id: number
  path: string
  line: number
  end: number
  excerpt: string
  reason: string
  role: "edit" | "reference" | "other"
}
export type IndexName = Pick<IndexHit, "id" | "path">
export type IndexDetail = {
  id: number
  path: string
  text: string
  symbols: { name: string; kind: string; line: number; end: number }[]
  imports: { specifier: string; line: number; id?: number; path?: string }[]
  usedBy: { id: number; path: string; line: number }[]
  language: string
}
export type Resource = {path:string;kind:"skill"|"document"|"image";body:string}
export type Bundle = {
  slug:string;version:string;origin:"codex"|"legacy"|"dsh"|"skill"|"native";source_hash:string
  files:Resource[];connections:string[]
}
export type BundleRow=Pick<Bundle,"slug"|"version"|"origin">&{
  id:number;revision:number;enabled:boolean;digest:string;files:number;skills:number;connections:number
}
export type ImportReview={token:string;bundle:Bundle;notes:string[];blocked:boolean}
export type InboxEntry = {
  id:string;name:string;size:number;change?:"added"|"modified";previous?:number
}
export type InboxState = {
  session:string;card:string;name:string;board:number;watch:"manual"|"watching"|"retrying"|"stopped"
  changed:boolean;revision:number;entries:InboxEntry[];deleted:string[];skipped:number
}
export type PersonalAction = "status" | "connect" | "reauthorize" | "cancel" | "configure" | "select" | "toggle" | "set_models" | "activate" | "remove" | "disconnect" | "usage"
export type PlanModel = { display_name: string; slug: string }
export type PlanCatalog = { models: (PlanModel & { ticket: string })[]; expires_at: number }
export type PlanModels = { config_revision: number; selected?: PlanModel; models?: PlanModel[]; catalog?: PlanCatalog }
export type PersonalView = PlanModels & {
  auth_state: "disconnected" | "authorizing" | "identity_only" | "authorized" | "reauth_required"
  quota_state: "unknown" | "available" | "limit_reached" | "unavailable"
  account_label?: string
  configured: boolean
  notice?: string
  flow?: string
}
// Shared by the native window controls, the desktop header and embedded task views.
export const captionHeight = 40
export type WorkAppearanceColors = {accent:string; fill:string; paper:string; ink:string}
export type WorkAppearance = {theme:"light"|"dark"; size:"compact"|"standard"|"large"; colors?:WorkAppearanceColors}
export type WorkSurface = "work" | "history" | "project" | "custom" | "reflect"
export type CustomProviderId = "OpenAI" | "Claude" | "Gemini" | "DeepSeek"
export type ConfiguredModels = {
  plan?: PlanModels
  custom: { id: CustomProviderId; model: string }[]
  busy?: boolean
}
import type { PlanOffer, PlanResult, PlanSelection } from "./workPlan"
export type WorkExit = {status:"setup"|"unavailable"} | {status:"closed"; asset?:number; offer?:PlanOffer; projectPlan?:string; reflection?:import("./reflection").Reflection}
import type { LoopRequest, LoopRef, LoopView } from "./toolLoop"
export type Desktop = {
  learning?:import("./learning").LearningApi
  bots?:import("./bots").BotApi
  recipient?:(enabled:boolean)=>Promise<boolean>
  locale:import("./uiLocale").LocaleApi
  onLocale:(listener:(snapshot:import("./uiLocale").LocaleState)=>void)=>()=>void
  runtime:import("./runtime").RuntimeApi
  onRuntimeClosed:(receive:()=>void)=>()=>void
  library: import("./library").LibraryAPI
  hasStudio: () => Promise<boolean>
  projects: import("./projectTasks").ProjectAPI
  setCaptionTheme: (theme: WorkAppearance["theme"],size:WorkAppearance["size"],colors?:WorkAppearanceColors,followSystem?:boolean) => Promise<void>
  openWork: (surface:WorkSurface)=>Promise<WorkExit>
  homeChat: (request:import("./homeChat").ChatRequest)=>Promise<import("./homeChat").ChatResult>
  claimChat: (ticket:string,body:string,fields?:import("./homeChat").TeamFields)=>(()=>Promise<import("./homeChat").ChatResult>)|undefined
  configuredModels: () => Promise<ConfiguredModels>
  loopStart:(request:LoopRequest)=>Promise<LoopView>
  loopStatus:(source:LoopRef)=>Promise<LoopView>
  loopStop:(source:LoopRef)=>Promise<LoopView>
  startRounds:(request:import("./rounds").RoundRequest)=>Promise<import("./rounds").RoundResult>
  runWorkPlan:(selection:PlanSelection)=>Promise<PlanResult>
  personal: (action:PersonalAction, revision?:number, flow?:string, ticket?:string, extra?:{tickets?:string[];slug?:string})=>Promise<PersonalView>
  previewBundle:(board:number,kind:"file"|"folder")=>Promise<ImportReview|null>
  saveBundle:(token:string)=>Promise<BundleRow[]|null>
  discardBundle:(token:string)=>Promise<void>
  listBundles:(board:number)=>Promise<BundleRow[]>
  readBundle:(board:number,id:number,revision:number)=>Promise<Bundle>
  switchBundle:(board:number,id:number,revision:number,enabled:boolean)=>Promise<BundleRow[]|null>
  useSkill:(board:number,id:number,revision:number,item:number)=>Promise<{text:string;digest:string}>
  inboxOpen:(board:number,card?:string)=>Promise<InboxState|null>
  inboxStatus:()=>Promise<InboxState|null>
  inboxList:()=>Promise<InboxState[]>
  inboxDisconnect:(board:number)=>Promise<void>
  inboxAction:(session:string, action:"refresh"|"watch"|"pause"|"close")=>Promise<InboxState|null>
  inboxImport:(session:string,revision:number,id:string)=>Promise<Snapshot|null>
  onInbox:(notify:(info:InboxState[])=>void)=>()=>void
  toolSearch: (board: number, mode: TaskMode, query: string) => Promise<ToolHit[]>
  toolDescribe: (binding: ToolBinding) => Promise<ToolDetails>
  progress: (key: string, known?: string) => Promise<ChiefDelta>
  indexOpen: (board: number) => Promise<IndexInfo | null>
  indexRefresh: (session: string) => Promise<IndexInfo>
  indexClose: (session: string) => Promise<void>
  onIndexClosed: (listener: (session: string) => void) => () => void
  indexNames: (session: string, board: number) => Promise<IndexName[]>
  indexSearch: (session: string, query: string) => Promise<IndexHit[]>
  indexDetail: (session: string, id: number) => Promise<IndexDetail>
  indexImport: (session: string, revision: number, ids: number[]) => Promise<{ ids: number[]; snapshot: Snapshot }>
  command: (cmd: Command) => Promise<Snapshot>
  read: (id: number) => Promise<string>
  find: (query: string) => Promise<number[]>
  importFiles: (previous?: number, space?: string) => Promise<null | { ids: number[]; snapshot: Snapshot }>
  exportFile: (id: number) => Promise<boolean>
}
declare global {
  interface Window {
    harness: Desktop
  }
}
