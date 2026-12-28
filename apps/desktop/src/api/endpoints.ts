import { download, request } from "./client";
import type {
  GuardianAccessRow,
  ParentAccessCode,
  ParentAppStatus,
  ParentConversation,
  ParentConversationRow,
  ParentMessage,
  ParentNotice,
  ParentNoticeBody,
  ApiKey,
  ApiKeyBody,
  ApiKeyCall,
  ApiKeysView,
  CreatedApiKey,
  AuthOptions,
  DirectorySettings,
  DirectorySettingsBody,
  DirectoryTestResult,
  AssetBody,
  AssetView,
  InventoryCategory,
  InventoryLocation,
  InventoryRecipient,
  InventoryStockRow,
  ItemBody,
  ItemDetail,
  ItemView,
  LocationBody,
  MovementBody,
  MovementResult,
  MovementView,
  RecipientKind,
  AllocateBody,
  AllocationPatch,
  AllocationView,
  HostelBoard,
  HostelBody,
  HostelDetail,
  HostelView,
  HostelRegisterBody,
  RegisterKind,
  HostelRegisterEntry,
  HostelRoomBody,
  HostelRoom,
  AssignBody,
  AssignResult,
  AssignmentPatch,
  AssignmentView,
  BulkAssignResult,
  RouteBody,
  RouteDetail,
  RouteRoster,
  RouteView,
  TransportSettings,
  TransportStudent,
  Vehicle,
  VehicleBody,
  BookBody,
  BookDetail,
  BookView,
  CopyCondition,
  CopyLookup,
  CopyStatus,
  CopyView,
  IssueBody,
  LibraryCopy,
  LibraryMember,
  LibraryMemberKind,
  LibrarySettings,
  LoanView,
  MemberPage,
  ReturnBody,
  SettleResult,
  StockRow,
  AdmissionSettings,
  AdmissionStage,
  AdmissionsBoard,
  ApplicationBody,
  ApplicationDetail,
  ApplicationView,
  BulkMoveResult,
  ConversionResult,
  StageBody,
  LeaveBalance,
  LeaveBalanceBody,
  LeaveRequest,
  LeaveRequestBody,
  LeaveRequestsView,
  LeaveSettings,
  LeaveType,
  LeaveTypeBody,
  StaffRegisterView,
  StudentLeaveBody,
  StudentLeaveList,
  StudentLeaveRequest,
  AbsenceBody,
  CoverBody,
  GenerateBody,
  LessonBody,
  Room,
  RoomBody,
  RuleBody,
  SheetDay,
  ShiftBody,
  SlotOption,
  SubstitutionsView,
  SwapOption,
  Timetable,
  TimetableAbsence,
  TimetableCard,
  TimetableJob,
  TimetableLesson,
  TimetableRule,
  TimetableSetup,
  TimetableShift,
  TimetableView,
  RolloverPreview,
  RolloverReport,
  ImportBatch,
  ImportField,
  ImportKind,
  ImportPreview,
  ImportRequest,
  ImportResult,
  ParsedFile,
  SavedMapping,
  BackupFile,
  BackupRun,
  BackupSettings,
  UpdateHub,
  UpdatePermit,
  UpdateSettings,
  BackupStatus,
  RestorePreview,
  RestoreResult,
  AssessmentType,
  GradingScheme,
  MarksSheetView,
  MaxMarksLine,
  ReportCard,
  ResultSheet,
  SaveMarksRequest,
  SheetsView,
  AbsenteeRow,
  CalendarView,
  DashboardView,
  Holiday,
  RegisterView,
  SaveSheetRequest,
  SheetHistoryEntry,
  SheetView,
  StaffDayView,
  StaffHistoryView,
  StaffStatus,
  StatusView,
  StudentAttendanceView,
  AcademicYear,
  Collections,
  Defaulter,
  FeeConcession,
  FeeHead,
  FeePolicy,
  FeeStructureLine,
  FeeVoucherRow,
  CreateLoginBody,
  CreateUserBody,
  DemoSetupRequest,
  GenerationReport,
  LateFeeReport,
  LocaleLists,
  SchoolProfileUpdate,
  UpdateLoginBody,
  UploadMarksRequest,
  UploadMarksResult,
  UserAccount,
  Ledger,
  PaymentMethod,
  ReceiptDetail,
  VoucherDetail,
  VoucherStatus,
  Assignment,
  DuplicateMatch,
  FeaturesResponse,
  GuardianInput,
  GuardianLink,
  GuardianView,
  HealthResponse,
  LoginRequest,
  LoginResponse,
  MeResponse,
  NewStudentRequest,
  Page,
  SchoolClass,
  SchoolSettings,
  SchoolSummary,
  Section,
  SetupRequest,
  SetupResponse,
  SetupStatus,
  Staff,
  StudentDetail,
  StudentListQuery,
  StudentListRow,
  StudentPatch,
  StudentStatus,
  Subject,
  ReportCatalogueModule,
  ReportDocument,
  ReportLang,
  BuilderCatalogue,
  CustomReport,
  CustomReportRequest,
  ReportDefinition,
  ExamStructure,
  Formula,
  Term,
  BoardCandidate,
  BoardExamRequest,
  BoardExamView,
  BoardImportPreview,
  BoardImportRequest,
  BoardParsedFile,
  BoardRequest,
  BoardResultSheet,
  ExamBoard,
  StudentBoardResult,
  ClassSubjectIds,
  SubjectGroup,
  SubjectGroupRequest,
  SectionAllocations,
  AllocationLine,
  StudentSubjects,
  AllocationParsedFile,
  AllocationImportRequest,
  AllocationImportPreview,
  AllocationImportSummary,
  TeacherGrid,
  ClassSections,
  BalancePreview,
  RollNumbersMode,
  MovesApplied,
  EditionSettings,
  Edition,
  NexusLinkStatus,
  NexusEscrowView,
  NexusLeaveOutcome,
  NexusOverwrite,
  ConsentType,
  ConsentTypeRequest,
  StudentConsents,
  ConsentRecordRequest,
  SectionConsents,
  ConsentBulkLine,
  HealthCheck,
} from "./types";

function qs(params: object): string {
  const parts = Object.entries(params as Record<string, unknown>)
    .filter(([, v]) => v !== undefined && v !== null && v !== "")
    .map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(String(v))}`);
  return parts.length ? `?${parts.join("&")}` : "";
}

export const api = {
  health: () => request<HealthResponse>("/health", { auth: false }),
  features: () => request<FeaturesResponse>("/system/features", { auth: false }),
  setupStatus: () => request<SetupStatus>("/setup/status", { auth: false }),
  demoSetup: (body: DemoSetupRequest) =>
    request<SetupResponse>("/setup/demo", { method: "POST", body, auth: false }),
  setup: (body: SetupRequest) =>
    request<SetupResponse>("/setup", { method: "POST", body, auth: false }),
  login: (body: LoginRequest) =>
    request<LoginResponse>("/auth/login", { method: "POST", body, auth: false }),
  logout: () => request<void>("/auth/logout", { method: "POST" }),
  /** Change the signed-in user's own password; other sessions of the user are ended. */
  changeOwnPassword: (current_password: string, new_password: string) =>
    request<void>("/auth/password", {
      method: "POST",
      body: { current_password, new_password },
    }),
  me: () => request<MeResponse>("/auth/me"),
  currentSchool: () => request<SchoolSummary>("/schools/current"),
  updateSchool: (body: SchoolProfileUpdate) =>
    request<SchoolSummary>("/schools/current", { method: "PATCH", body }),
  localeLists: () => request<LocaleLists>("/system/locale"),
  users: () => request<UserAccount[]>("/users"),
  createUser: (body: CreateUserBody) => request<UserAccount>("/users", { method: "POST", body }),
  updateUser: (id: string, body: UpdateLoginBody) =>
    request<UserAccount>(`/users/${id}`, { method: "PATCH", body }),
  resetUserPassword: (id: string, password: string) =>
    request<UserAccount>(`/users/${id}/password`, { method: "POST", body: { password } }),

  // Academic structure
  academicYears: () => request<AcademicYear[]>("/academic-years"),
  createAcademicYear: (body: {
    start_year: number;
    start_month: number;
    name?: string;
    activate?: boolean;
  }) => request<AcademicYear>("/academic-years", { method: "POST", body }),
  activateAcademicYear: (id: string) =>
    request<AcademicYear>(`/academic-years/${id}/activate`, { method: "POST", body: {} }),
  classes: () => request<SchoolClass[]>("/classes"),
  createClass: (body: { name: string; level: number }) =>
    request<SchoolClass>("/classes", { method: "POST", body }),
  updateClass: (id: string, body: { name?: string; level?: number }) =>
    request<SchoolClass>(`/classes/${id}`, { method: "PATCH", body }),
  classSubjects: (id: string) => request<ClassSubjectIds>(`/classes/${id}/subjects`),
  setClassSubjects: (id: string, subject_ids: string[], elective_ids?: string[]) =>
    request<ClassSubjectIds>(`/classes/${id}/subjects`, {
      method: "PUT",
      body: { subject_ids, elective_ids },
    }),
  subjects: () => request<Subject[]>("/subjects"),
  createSubject: (body: { name: string; code: string }) =>
    request<Subject>("/subjects", { method: "POST", body }),
  updateSubject: (id: string, body: { name?: string; code?: string }) =>
    request<Subject>(`/subjects/${id}`, { method: "PATCH", body }),
  sections: (params: { academic_year_id?: string; class_id?: string } = {}) =>
    request<Section[]>(`/sections${qs(params)}`),
  createSection: (body: {
    class_id: string;
    academic_year_id: string;
    name: string;
    class_teacher_id?: string | null;
    capacity?: number | null;
  }) => request<Section>("/sections", { method: "POST", body }),
  updateSection: (
    id: string,
    body: { name?: string; class_teacher_id?: string | null; capacity?: number | null },
  ) => request<Section>(`/sections/${id}`, { method: "PATCH", body }),

  // Staff
  staff: (q?: string) => request<Staff[]>(`/staff${qs({ q })}`),
  staffMember: (id: string) => request<Staff>(`/staff/${id}`),
  createStaffLogin: (id: string, body: CreateLoginBody) =>
    request<Staff>(`/staff/${id}/login`, { method: "POST", body }),
  updateStaffLogin: (id: string, body: UpdateLoginBody) =>
    request<Staff>(`/staff/${id}/login`, { method: "PATCH", body }),
  resetStaffPassword: (id: string, password: string) =>
    request<Staff>(`/staff/${id}/login/password`, { method: "POST", body: { password } }),
  createStaff: (body: Partial<Staff>) => request<Staff>("/staff", { method: "POST", body }),
  updateStaff: (id: string, body: Partial<Staff>) =>
    request<Staff>(`/staff/${id}`, { method: "PATCH", body }),
  staffAssignments: (id: string) =>
    request<{ assignments: Assignment[] }>(`/staff/${id}/assignments`),
  setStaffAssignments: (id: string, assignments: Assignment[]) =>
    request<{ assignments: Assignment[] }>(`/staff/${id}/assignments`, {
      method: "PUT",
      body: { assignments },
    }),

  // Students
  students: (params: StudentListQuery = {}) =>
    request<Page<StudentListRow>>(`/students${qs(params)}`),
  student: (id: string) => request<StudentDetail>(`/students/${id}`),
  createStudent: (body: NewStudentRequest) =>
    request<StudentDetail>("/students", { method: "POST", body }),
  updateStudent: (id: string, body: StudentPatch) =>
    request<StudentDetail>(`/students/${id}`, { method: "PATCH", body }),
  checkDuplicates: (body: {
    full_name: string;
    father_name: string;
    date_of_birth: string;
    cnic?: string;
    exclude_id?: string;
  }) => request<DuplicateMatch[]>("/students/check-duplicates", { method: "POST", body }),
  withdrawStudent: (
    id: string,
    body: { status: StudentStatus; left_on?: string; reason?: string },
  ) => request<StudentDetail>(`/students/${id}/withdraw`, { method: "POST", body }),
  enrolStudent: (id: string, body: { section_id: string; roll_no?: number | null }) =>
    request<StudentDetail>(`/students/${id}/enrol`, { method: "POST", body }),
  setStudentPhoto: (id: string, body: { mime: string; data: string }) =>
    request<void>(`/students/${id}/photo`, { method: "PUT", body }),
  deleteStudentPhoto: (id: string) => request<void>(`/students/${id}/photo`, { method: "DELETE" }),
  linkGuardian: (id: string, body: GuardianInput) =>
    request<GuardianLink[]>(`/students/${id}/guardians`, { method: "POST", body }),
  unlinkGuardian: (id: string, guardianId: string) =>
    request<GuardianLink[]>(`/students/${id}/guardians/${guardianId}`, { method: "DELETE" }),
  searchGuardians: (q: string) => request<GuardianView[]>(`/guardians${qs({ q })}`),
  updateGuardian: (id: string, body: Partial<GuardianView>) =>
    request<GuardianView>(`/guardians/${id}`, { method: "PATCH", body }),

  // Nexus link (joining a school network)
  nexusLink: () => request<NexusLinkStatus>("/nexus/link"),
  nexusJoin: (hub_url: string, join_code: string) =>
    request<NexusLinkStatus>("/nexus/link/join", { method: "POST", body: { hub_url, join_code } }),
  nexusSync: () => request<NexusLinkStatus>("/nexus/link/sync", { method: "POST", body: {} }),
  nexusLeave: (reason: string) =>
    request<NexusLeaveOutcome>("/nexus/link/leave", { method: "POST", body: { reason } }),
  nexusOverwrites: () => request<NexusOverwrite[]>("/nexus/link/overwrites?page_size=20"),
  nexusEscrow: () => request<NexusEscrowView>("/nexus/link/escrow"),
  nexusEscrowDeposit: (password: string) =>
    request<NexusEscrowView>("/nexus/link/escrow", { method: "POST", body: { password } }),
  nexusEscrowWithdraw: () => request<NexusEscrowView>("/nexus/link/escrow", { method: "DELETE" }),

  // Settings
  editionSettings: () => request<EditionSettings>("/settings/edition"),
  updateEdition: (edition: Edition) =>
    request<EditionSettings>("/settings/edition", { method: "PUT", body: { edition } }),
  schoolSettings: () => request<SchoolSettings>("/settings/school"),
  updateSchoolSettings: (body: SchoolSettings) =>
    request<SchoolSettings>("/settings/school", { method: "PUT", body }),

  // Fees
  feePolicy: () => request<FeePolicy>("/fees/policy"),
  updateFeePolicy: (body: FeePolicy) => request<FeePolicy>("/fees/policy", { method: "PUT", body }),
  feeHeads: () => request<FeeHead[]>("/fees/heads"),
  createFeeHead: (body: { name: string; code: string; is_recurring: boolean; position?: number }) =>
    request<FeeHead>("/fees/heads", { method: "POST", body }),
  updateFeeHead: (id: string, body: Partial<FeeHead>) =>
    request<FeeHead>(`/fees/heads/${id}`, { method: "PATCH", body }),
  feeStructure: (academic_year_id: string, class_id?: string) =>
    request<FeeStructureLine[]>(`/fees/structure${qs({ academic_year_id, class_id })}`),
  setFeeStructure: (body: {
    academic_year_id: string;
    class_id: string;
    lines: Array<{ fee_head_id: string; amount: string }>;
  }) => request<FeeStructureLine[]>("/fees/structure", { method: "PUT", body }),
  concessions: (studentId: string) =>
    request<FeeConcession[]>(`/fees/students/${studentId}/concessions`),
  createConcession: (
    studentId: string,
    body: { kind: string; percent?: string; amount?: string; reason: string; valid_from?: string },
  ) => request<FeeConcession>(`/fees/students/${studentId}/concessions`, { method: "POST", body }),
  endConcession: (id: string) => request<void>(`/fees/concessions/${id}`, { method: "DELETE" }),
  vouchers: (params: {
    month?: string;
    class_id?: string;
    section_id?: string;
    status?: VoucherStatus | "";
    student_id?: string;
    q?: string;
  }) => request<FeeVoucherRow[]>(`/fees/vouchers${qs(params)}`),
  generateVouchers: (body: { month: string; class_id?: string; section_id?: string }) =>
    request<GenerationReport>("/fees/vouchers/generate", { method: "POST", body }),
  voucher: (id: string) => request<VoucherDetail>(`/fees/vouchers/${id}`),
  runLateFees: (as_of?: string) =>
    request<LateFeeReport>("/fees/late-fees/run", { method: "POST", body: { as_of } }),
  payVoucher: (
    id: string,
    body: {
      amount: string;
      method: PaymentMethod;
      reference?: string;
      note?: string;
      paid_on?: string;
    },
  ) =>
    request<{ receipt: ReceiptDetail; voucher: VoucherDetail }>(`/fees/vouchers/${id}/payments`, {
      method: "POST",
      body,
    }),
  waiveLateFee: (id: string, reason: string) =>
    request<VoucherDetail>(`/fees/vouchers/${id}/waive-late-fee`, {
      method: "POST",
      body: { reason },
    }),
  cancelVoucher: (id: string, reason: string) =>
    request<VoucherDetail>(`/fees/vouchers/${id}/cancel`, { method: "POST", body: { reason } }),
  receipt: (id: string) => request<ReceiptDetail>(`/fees/receipts/${id}`),
  reverseReceipt: (id: string, reason: string) =>
    request<ReceiptDetail>(`/fees/receipts/${id}/reverse`, { method: "POST", body: { reason } }),
  ledger: (studentId: string) => request<Ledger>(`/fees/students/${studentId}/ledger`),
  defaulters: (params: { as_of?: string; class_id?: string; min_days?: number } = {}) =>
    request<Defaulter[]>(`/fees/defaulters${qs(params)}`),
  collections: (date?: string) => request<Collections>(`/fees/collections${qs({ date })}`),

  // Attendance
  dashboard: () => request<DashboardView>("/dashboard"),
  calendar: (params: { from?: string; to?: string } = {}) =>
    request<CalendarView>(`/attendance/calendar${qs(params)}`),
  setWeekend: (weekend_days: number[]) =>
    request<CalendarView>("/attendance/calendar/weekend", {
      method: "PUT",
      body: { weekend_days },
    }),
  createHoliday: (body: { name: string; starts_on: string; ends_on?: string }) =>
    request<Holiday>("/attendance/calendar/holidays", { method: "POST", body }),
  deleteHoliday: (id: string) =>
    request<void>(`/attendance/calendar/holidays/${id}`, { method: "DELETE" }),
  attendanceSheet: (section_id: string, date: string) =>
    request<SheetView>(`/attendance/sheet${qs({ section_id, date })}`),
  saveAttendanceSheet: (body: SaveSheetRequest) =>
    request<SheetView>("/attendance/sheet", { method: "PUT", body }),
  attendanceSheetHistory: (section_id: string, date: string) =>
    request<SheetHistoryEntry[]>(`/attendance/sheet/history${qs({ section_id, date })}`),
  attendanceStatus: (date?: string) => request<StatusView>(`/attendance/status${qs({ date })}`),
  absentees: (params: { date?: string; class_id?: string } = {}) =>
    request<AbsenteeRow[]>(`/attendance/absentees${qs(params)}`),
  attendanceRegister: (section_id: string, month: string) =>
    request<RegisterView>(`/attendance/register${qs({ section_id, month })}`),
  studentAttendance: (studentId: string, params: { from?: string; to?: string } = {}) =>
    request<StudentAttendanceView>(`/attendance/students/${studentId}${qs(params)}`),
  staffAttendance: (date?: string) => request<StaffDayView>(`/attendance/staff${qs({ date })}`),
  saveStaffAttendance: (body: {
    date: string;
    entries: Array<{ staff_id: string; status: StaffStatus; note?: string; arrived_at?: string }>;
  }) => request<StaffDayView>("/attendance/staff", { method: "PUT", body }),
  staffAttendanceHistory: (staffId: string, params: { from?: string; to?: string } = {}) =>
    request<StaffHistoryView>(`/attendance/staff/${staffId}${qs(params)}`),

  // Exams
  assessments: (academic_year_id: string) =>
    request<AssessmentType[]>(`/exams/assessments${qs({ academic_year_id })}`),
  createAssessment: (body: {
    academic_year_id: string;
    name: string;
    weight?: string;
    position?: number;
    term_id?: string;
    kind?: "entered" | "calculated";
    formula?: Formula;
  }) => request<AssessmentType>("/exams/assessments", { method: "POST", body }),
  defaultAssessments: (academic_year_id: string, terms = 1) =>
    request<AssessmentType[]>("/exams/assessments/defaults", {
      method: "POST",
      body: { academic_year_id, terms },
    }),
  renameAssessment: (
    id: string,
    body: { name: string; position?: number; term_id?: string; formula?: Formula },
  ) => request<AssessmentType>(`/exams/assessments/${id}`, { method: "PATCH", body }),
  examStructure: (academic_year_id: string) =>
    request<ExamStructure>(`/exams/structure${qs({ academic_year_id })}`),
  terms: (academic_year_id: string) => request<Term[]>(`/exams/terms${qs({ academic_year_id })}`),
  createTerm: (body: {
    academic_year_id: string;
    name: string;
    position?: number;
    starts_on?: string | null;
    ends_on?: string | null;
    weight?: string;
  }) => request<Term>("/exams/terms", { method: "POST", body }),
  updateTerm: (
    id: string,
    body: { name: string; position?: number; starts_on?: string | null; ends_on?: string | null },
  ) => request<Term>(`/exams/terms/${id}`, { method: "PUT", body }),
  deleteTerm: (id: string) => request<void>(`/exams/terms/${id}`, { method: "DELETE" }),
  setTermWeights: (academic_year_id: string, weights: Array<{ id: string; weight: string }>) =>
    request<Term[]>("/exams/terms/weights", { method: "PUT", body: { academic_year_id, weights } }),
  deleteAssessment: (id: string) => request<void>(`/exams/assessments/${id}`, { method: "DELETE" }),
  setWeights: (academic_year_id: string, weights: Array<{ id: string; weight: string }>) =>
    request<AssessmentType[]>("/exams/assessments/weights", {
      method: "PUT",
      body: { academic_year_id, weights },
    }),
  grading: () => request<GradingScheme>("/exams/grading"),
  setGrading: (body: GradingScheme) =>
    request<GradingScheme>("/exams/grading", { method: "PUT", body }),
  maxMarks: (assessment_id: string, class_id: string) =>
    request<MaxMarksLine[]>(`/exams/max-marks${qs({ assessment_id, class_id })}`),
  setMaxMarks: (body: {
    assessment_id: string;
    class_id: string;
    lines: Array<{ subject_id: string; max_marks: string }>;
  }) => request<MaxMarksLine[]>("/exams/max-marks", { method: "PUT", body }),
  examSheets: (assessment_id: string, section_id: string) =>
    request<SheetsView>(`/exams/sheets${qs({ assessment_id, section_id })}`),
  examSheet: (assessment_id: string, section_id: string, subject_id: string) =>
    request<MarksSheetView>(`/exams/sheet${qs({ assessment_id, section_id, subject_id })}`),
  downloadMarksTemplate: (assessment_id: string, section_id: string, subject_id: string) =>
    download(`/exams/sheet/template${qs({ assessment_id, section_id, subject_id })}`),
  uploadMarks: (body: UploadMarksRequest) =>
    request<UploadMarksResult>("/exams/sheet/upload", { method: "POST", body }),
  saveMarks: (body: SaveMarksRequest) =>
    request<MarksSheetView>("/exams/sheet", { method: "PUT", body }),
  submitSheet: (id: string) =>
    request<MarksSheetView>(`/exams/sheets/${id}/submit`, { method: "POST", body: {} }),
  approveSheet: (id: string) =>
    request<MarksSheetView>(`/exams/sheets/${id}/approve`, { method: "POST", body: {} }),
  reopenSheet: (id: string) =>
    request<MarksSheetView>(`/exams/sheets/${id}/reopen`, { method: "POST", body: {} }),
  sectionResults: (assessment_id: string, section_id: string) =>
    request<ResultSheet>(`/exams/results/section${qs({ assessment_id, section_id })}`),
  sectionReportCards: (section_id: string) =>
    request<ReportCard[]>(`/exams/results/section/report-cards${qs({ section_id })}`),
  studentReportCard: (studentId: string, academic_year_id?: string) =>
    request<ReportCard>(`/exams/results/student/${studentId}${qs({ academic_year_id })}`),

  // Updates (the desktop shell does the rest; see app/updates.ts)
  updatePermit: () => request<UpdatePermit>("/updates/permit"),
  updateHub: (to: string) => request<UpdateHub>(`/updates/hub${qs({ to })}`),
  saveUpdateSettings: (body: UpdateSettings) =>
    request<UpdateSettings>("/updates/settings", { method: "PUT", body }),

  // Backup
  backupStatus: () => request<BackupStatus>("/backup/status"),
  backupSettings: () => request<BackupSettings>("/backup/settings"),
  saveBackupSettings: (body: BackupSettings) =>
    request<BackupSettings>("/backup/settings", { method: "PUT", body }),
  runBackup: () => request<BackupRun>("/backup/run", { method: "POST", body: {} }),
  backupRuns: (limit = 20) => request<BackupRun[]>(`/backup/runs${qs({ limit })}`),
  backupFiles: () => request<BackupFile[]>("/backup/files"),
  previewRestore: (path: string) =>
    request<RestorePreview>("/backup/preview", { method: "POST", body: { path } }),
  restoreBackup: (body: {
    path: string;
    password?: string;
    recovery_key?: string;
    released_key?: string;
    /** Needed while joined to a school network. */
    confirm_network?: boolean;
  }) => request<RestoreResult>("/backup/restore", { method: "POST", body }),
  changeBackupPassword: (body: {
    current_password?: string;
    recovery_key?: string;
    released_key?: string;
    new_password: string;
  }) => request<void>("/backup/password", { method: "POST", body }),
  unlockBackups: (body: { password?: string; recovery_key?: string }) =>
    request<void>("/backup/unlock", { method: "POST", body }),

  // Imports and export
  importFields: (kind: ImportKind) => request<ImportField[]>(`/imports/fields/${kind}`),
  downloadTemplate: (kind: ImportKind, format: "xlsx" | "csv") =>
    download(`/imports/templates/${kind}?format=${format}`),
  parseImport: (body: {
    kind: ImportKind;
    file_name: string;
    content_base64: string;
    sheet?: string;
  }) => request<ParsedFile>("/imports/parse", { method: "POST", body }),
  importMapping: (kind: ImportKind) => request<SavedMapping | null>(`/imports/mappings/${kind}`),
  previewImport: (body: ImportRequest) =>
    request<ImportPreview>("/imports/preview", { method: "POST", body }),
  applyImport: (body: ImportRequest) =>
    request<ImportResult>("/imports/apply", { method: "POST", body }),
  /** The dry run as a workbook to keep; writes nothing. */
  downloadImportReport: (body: ImportRequest) => download("/imports/report", body),
  dataHealth: () => request<HealthCheck[]>("/data-health"),
  /** The whole school as one workbook. */
  exportEverything: () => download("/export/everything"),
  boards: () => request<ExamBoard[]>("/boards"),
  createBoard: (body: BoardRequest) => request<ExamBoard>("/boards", { method: "POST", body }),
  updateBoard: (id: string, body: BoardRequest) =>
    request<ExamBoard>(`/boards/${id}`, { method: "PUT", body }),
  deleteBoard: (id: string) => request<void>(`/boards/${id}`, { method: "DELETE" }),
  boardExams: (params: { board_id?: string; academic_year_id?: string } = {}) =>
    request<BoardExamView[]>(`/boards/exams${qs(params)}`),
  boardExam: (id: string) => request<BoardExamView>(`/boards/exams/${id}`),
  createBoardExam: (body: BoardExamRequest) =>
    request<BoardExamView>("/boards/exams", { method: "POST", body }),
  updateBoardExam: (id: string, body: BoardExamRequest) =>
    request<BoardExamView>(`/boards/exams/${id}`, { method: "PUT", body }),
  deleteBoardExam: (id: string) => request<void>(`/boards/exams/${id}`, { method: "DELETE" }),
  boardCandidates: (examId: string) =>
    request<BoardCandidate[]>(`/boards/exams/${examId}/candidates`),
  registerCandidates: (
    examId: string,
    body: { student_ids?: string[]; class_id?: string; section_id?: string; group_name?: string },
  ) =>
    request<{ added: number; candidates: BoardCandidate[] }>(`/boards/exams/${examId}/candidates`, {
      method: "POST",
      body,
    }),
  updateCandidate: (
    id: string,
    body: { roll_no?: string; registration_no?: string; group_name?: string },
  ) => request<BoardCandidate>(`/boards/candidates/${id}`, { method: "PUT", body }),
  removeCandidate: (id: string) => request<void>(`/boards/candidates/${id}`, { method: "DELETE" }),
  boardResults: (examId: string) => request<BoardResultSheet>(`/boards/exams/${examId}/results`),
  parseBoardResults: (examId: string, body: { file_name: string; content_base64: string }) =>
    request<BoardParsedFile>(`/boards/exams/${examId}/results/parse`, { method: "POST", body }),
  previewBoardResults: (examId: string, body: BoardImportRequest) =>
    request<BoardImportPreview>(`/boards/exams/${examId}/results/preview`, {
      method: "POST",
      body,
    }),
  applyBoardResults: (examId: string, body: BoardImportRequest) =>
    request<{ batch_id: string; summary: BoardImportPreview["summary"] }>(
      `/boards/exams/${examId}/results/apply`,
      { method: "POST", body },
    ),
  studentBoardResults: (studentId: string) =>
    request<StudentBoardResult[]>(`/students/${studentId}/board-results`),
  // Subject allocation (M2 stage 6)
  subjectGroups: (classId: string) => request<SubjectGroup[]>(`/classes/${classId}/subject-groups`),
  createSubjectGroup: (classId: string, body: SubjectGroupRequest) =>
    request<SubjectGroup>(`/classes/${classId}/subject-groups`, { method: "POST", body }),
  updateSubjectGroup: (id: string, body: SubjectGroupRequest) =>
    request<SubjectGroup>(`/subject-groups/${id}`, { method: "PUT", body }),
  deleteSubjectGroup: (id: string) => request<void>(`/subject-groups/${id}`, { method: "DELETE" }),
  sectionAllocations: (sectionId: string) =>
    request<SectionAllocations>(`/sections/${sectionId}/subject-allocations`),
  setSectionAllocations: (sectionId: string, rows: AllocationLine[]) =>
    request<SectionAllocations>(`/sections/${sectionId}/subject-allocations`, {
      method: "PUT",
      body: { rows },
    }),
  studentSubjects: (studentId: string, academicYearId?: string) =>
    request<StudentSubjects>(
      `/students/${studentId}/subjects${qs({ academic_year_id: academicYearId })}`,
    ),
  setStudentSubjects: (
    studentId: string,
    body: { academic_year_id?: string; group_id?: string | null; subject_ids?: string[] },
  ) => request<StudentSubjects>(`/students/${studentId}/subjects`, { method: "PUT", body }),
  downloadAllocationTemplate: (sectionId: string) =>
    download(`/subject-allocations/import/template${qs({ section_id: sectionId })}`),
  parseAllocations: (body: { file_name: string; content_base64: string }) =>
    request<AllocationParsedFile>("/subject-allocations/import/parse", { method: "POST", body }),
  previewAllocations: (body: AllocationImportRequest) =>
    request<AllocationImportPreview>("/subject-allocations/import/preview", {
      method: "POST",
      body,
    }),
  applyAllocations: (body: AllocationImportRequest) =>
    request<{ batch_id: string; summary: AllocationImportSummary }>(
      "/subject-allocations/import/apply",
      { method: "POST", body },
    ),
  // Allocation screens (M2 stage 7)
  teacherGrid: (params: { academic_year_id?: string; class_id?: string } = {}) =>
    request<TeacherGrid>(`/allocation/teachers${qs(params)}`),
  setTeacherCell: (body: { section_id: string; subject_id: string; staff_id: string | null }) =>
    request<void>("/allocation/teachers/cell", { method: "PUT", body }),
  classSections: (classId: string, academicYearId?: string) =>
    request<ClassSections>(
      `/allocation/sections${qs({ class_id: classId, academic_year_id: academicYearId })}`,
    ),
  balanceSections: (body: {
    class_id: string;
    academic_year_id?: string;
    exclude_student_ids?: string[];
  }) => request<BalancePreview>("/allocation/balance", { method: "POST", body }),
  moveStudents: (body: {
    class_id: string;
    academic_year_id?: string;
    moves: Array<{ student_id: string; to_section_id: string }>;
    roll_numbers: RollNumbersMode;
  }) => request<MovesApplied>("/allocation/moves", { method: "POST", body }),
  // Consent manager (M2 stage 8)
  consentTypes: () => request<ConsentType[]>("/consent-types"),
  createConsentType: (body: ConsentTypeRequest) =>
    request<ConsentType>("/consent-types", { method: "POST", body }),
  updateConsentType: (id: string, body: ConsentTypeRequest) =>
    request<ConsentType>(`/consent-types/${id}`, { method: "PUT", body }),
  deleteConsentType: (id: string) => request<void>(`/consent-types/${id}`, { method: "DELETE" }),
  studentConsents: (studentId: string) =>
    request<StudentConsents>(`/students/${studentId}/consents`),
  recordConsent: (studentId: string, body: ConsentRecordRequest) =>
    request<StudentConsents>(`/students/${studentId}/consents`, { method: "POST", body }),
  sectionConsents: (sectionId: string) =>
    request<SectionConsents>(`/sections/${sectionId}/consents`),
  recordSectionConsents: (sectionId: string, rows: ConsentBulkLine[], recorded_on?: string) =>
    request<SectionConsents>(`/sections/${sectionId}/consents`, {
      method: "POST",
      body: { rows, recorded_on },
    }),
  // Printing through the PDF engine (v0.2.0-alpha B3)
  voucherPdf: (id: string, lang: "en" | "ur") =>
    download(`/fees/vouchers/${id}/pdf${qs({ lang })}`),
  vouchersPdf: (ids: string[], lang: "en" | "ur") =>
    download(`/fees/vouchers/pdf${qs({ ids: ids.join(","), lang })}`),
  reportCardsPdf: (params: { section_id?: string; student_id?: string }, lang: "en" | "ur") =>
    download(`/exams/report-cards/pdf${qs({ ...params, lang })}`),
  importBatches: () => request<ImportBatch[]>("/imports/batches"),
  rollbackImport: (id: string) =>
    request<ImportBatch>(`/imports/batches/${id}/rollback`, { method: "POST", body: {} }),
  exportList: (path: string, params: Record<string, string | number | undefined>) =>
    download(`/export/${path}${qs(params)}`),
  reports: (lang: ReportLang) => request<ReportCatalogueModule[]>(`/reports${qs({ lang })}`),
  runReport: (code: string, params: Record<string, string | undefined>, lang: ReportLang) =>
    request<ReportDocument>(`/reports/${code}${qs({ ...params, lang, format: "json" })}`),
  downloadReport: (
    code: string,
    params: Record<string, string | undefined>,
    lang: ReportLang,
    format: "pdf" | "xlsx",
  ) => download(`/reports/${code}${qs({ ...params, lang, format })}`),
  builderCatalogue: (lang: ReportLang) =>
    request<BuilderCatalogue>(`/reports/custom/sources${qs({ lang })}`),
  customReports: () => request<CustomReport[]>("/reports/custom"),
  createCustomReport: (body: CustomReportRequest) =>
    request<CustomReport>("/reports/custom", { method: "POST", body }),
  updateCustomReport: (id: string, body: CustomReportRequest) =>
    request<CustomReport>(`/reports/custom/${id}`, { method: "PUT", body }),
  deleteCustomReport: (id: string) => request<void>(`/reports/custom/${id}`, { method: "DELETE" }),
  previewCustomReport: (definition: ReportDefinition, name: string, lang: ReportLang, limit = 50) =>
    request<ReportDocument>("/reports/custom/run", {
      method: "POST",
      body: { definition, name, lang, limit },
    }),
  runCustomReport: (id: string, lang: ReportLang) =>
    request<ReportDocument>(`/reports/custom/${id}${qs({ lang, format: "json" })}`),
  downloadCustomReport: (id: string, lang: ReportLang, format: "pdf" | "xlsx") =>
    download(`/reports/custom/${id}${qs({ lang, format })}`),

  // Year rollover
  rolloverPreview: () => request<RolloverPreview>("/academic-years/rollover/preview"),
  rollover: (body: { retain: string[]; graduate: string[] }) =>
    request<RolloverReport>("/academic-years/rollover", { method: "POST", body }),

  // Timetable (Standard stage 1)
  timetableSetup: (academic_year_id?: string) =>
    request<TimetableSetup>(`/timetable/setup${qs({ academic_year_id })}`),
  createShift: (body: ShiftBody) =>
    request<TimetableShift>("/timetable/shifts", { method: "POST", body }),
  createDefaultShift: (academic_year_id?: string, name?: string) =>
    request<TimetableShift>("/timetable/shifts/default", {
      method: "POST",
      body: { academic_year_id, name },
    }),
  updateShift: (id: string, body: ShiftBody) =>
    request<TimetableShift>(`/timetable/shifts/${id}`, { method: "PUT", body }),
  deleteShift: (id: string) => request<void>(`/timetable/shifts/${id}`, { method: "DELETE" }),
  rooms: () => request<Room[]>("/timetable/rooms"),
  createRoom: (body: RoomBody) => request<Room>("/timetable/rooms", { method: "POST", body }),
  updateRoom: (id: string, body: RoomBody) =>
    request<Room>(`/timetable/rooms/${id}`, { method: "PUT", body }),
  deleteRoom: (id: string) => request<void>(`/timetable/rooms/${id}`, { method: "DELETE" }),
  createLesson: (body: LessonBody) =>
    request<TimetableLesson>("/timetable/lessons", { method: "POST", body }),
  updateLesson: (id: string, body: LessonBody) =>
    request<TimetableLesson>(`/timetable/lessons/${id}`, { method: "PUT", body }),
  deleteLesson: (id: string) => request<void>(`/timetable/lessons/${id}`, { method: "DELETE" }),
  seedLessons: (academic_year_id?: string, cards_per_week = 5) =>
    request<{ created: number }>("/timetable/lessons/seed", {
      method: "POST",
      body: { academic_year_id, cards_per_week },
    }),
  setTimetableRule: (body: RuleBody) =>
    request<TimetableRule>("/timetable/rules", { method: "PUT", body }),
  generateTimetable: (body: GenerateBody) =>
    request<TimetableJob>("/timetable/generate", { method: "POST", body }),
  timetableJob: (id: string) => request<TimetableJob>(`/timetable/generate/${id}`),
  cancelTimetableJob: (id: string) =>
    request<void>(`/timetable/generate/${id}/cancel`, { method: "POST" }),
  createTimetable: (name: string, academic_year_id?: string) =>
    request<Timetable>("/timetable/timetables", {
      method: "POST",
      body: { name, academic_year_id },
    }),
  timetable: (id: string) => request<TimetableView>(`/timetable/timetables/${id}`),
  currentTimetable: (academic_year_id?: string) =>
    request<TimetableView>(`/timetable/current${qs({ academic_year_id })}`),
  myTimetable: () => request<TimetableView>("/timetable/mine"),
  renameTimetable: (id: string, name: string) =>
    request<Timetable>(`/timetable/timetables/${id}`, { method: "PATCH", body: { name } }),
  deleteTimetable: (id: string) =>
    request<void>(`/timetable/timetables/${id}`, { method: "DELETE" }),
  publishTimetable: (id: string) =>
    request<Timetable>(`/timetable/timetables/${id}/publish`, { method: "POST" }),
  slotOptions: (id: string, lesson_id: string, number: number) =>
    request<SlotOption[]>(`/timetable/timetables/${id}/options${qs({ lesson_id, number })}`),
  moveCard: (
    id: string,
    body: {
      lesson_id: string;
      number: number;
      day: number;
      period: number;
      room_id?: string | null;
    },
  ) => request<TimetableView>(`/timetable/timetables/${id}/move`, { method: "POST", body }),
  swapOptions: (id: string, lesson_id: string, number: number) =>
    request<SwapOption[]>(`/timetable/timetables/${id}/swap-options${qs({ lesson_id, number })}`),
  swapCards: (
    id: string,
    body: { lesson_id: string; number: number; with_lesson_id: string; with_number: number },
  ) => request<TimetableView>(`/timetable/timetables/${id}/swap`, { method: "POST", body }),
  lockCard: (id: string, body: { lesson_id: string; number: number; locked: boolean }) =>
    request<TimetableCard>(`/timetable/timetables/${id}/lock`, { method: "POST", body }),
  printTimetable: (
    kind: "section" | "teacher" | "room",
    id: string,
    lang: string,
    timetable_id?: string,
  ) => download(`/timetable/print${qs({ kind, id, lang, timetable_id })}`),
  substitutions: (date?: string, academic_year_id?: string) =>
    request<SubstitutionsView>(`/timetable/substitutions${qs({ date, academic_year_id })}`),
  createAbsence: (body: AbsenceBody) =>
    request<TimetableAbsence>("/timetable/absences", { method: "POST", body }),
  deleteAbsence: (id: string) => request<void>(`/timetable/absences/${id}`, { method: "DELETE" }),
  setCover: (body: CoverBody) => request<unknown>("/timetable/covers", { method: "PUT", body }),
  clearCover: (absence_id: string, date: string, lesson_id: string, number: number) =>
    request<void>(`/timetable/covers${qs({ absence_id, date, lesson_id, number })}`, {
      method: "DELETE",
    }),
  coverSheet: (from: string, to: string) =>
    request<SheetDay[]>(`/timetable/cover-sheet${qs({ from, to })}`),
  downloadCoverSheet: (from: string, to: string, lang: string) =>
    download(`/timetable/cover-sheet/pdf${qs({ from, to, lang })}`),

  // Leave (Standard stage 2)
  leaveTypes: () => request<LeaveType[]>("/leave/types"),
  createLeaveType: (body: LeaveTypeBody) =>
    request<LeaveType>("/leave/types", { method: "POST", body }),
  updateLeaveType: (id: string, body: LeaveTypeBody) =>
    request<LeaveType>(`/leave/types/${id}`, { method: "PUT", body }),
  deleteLeaveType: (id: string) => request<void>(`/leave/types/${id}`, { method: "DELETE" }),
  leaveSettings: () => request<LeaveSettings>("/leave/settings"),
  updateLeaveSettings: (approver_staff_id: string | null) =>
    request<LeaveSettings>("/leave/settings", { method: "PUT", body: { approver_staff_id } }),
  leaveBalances: (params: { academic_year_id?: string; staff_id?: string } = {}) =>
    request<LeaveBalance[]>(`/leave/balances${qs(params)}`),
  setLeaveBalance: (body: LeaveBalanceBody) =>
    request<LeaveBalance[]>("/leave/balances", { method: "PUT", body }),
  leaveCarryOver: (from_academic_year_id: string, to_academic_year_id: string) =>
    request<{ written: number }>("/leave/balances/carry-over", {
      method: "POST",
      body: { from_academic_year_id, to_academic_year_id },
    }),
  leaveRequests: (
    params: {
      academic_year_id?: string;
      staff_id?: string;
      status?: string;
      from?: string;
      to?: string;
    } = {},
  ) => request<LeaveRequestsView>(`/leave/requests${qs(params)}`),
  createLeaveRequest: (body: LeaveRequestBody) =>
    request<LeaveRequest>("/leave/requests", { method: "POST", body }),
  decideLeaveRequest: (id: string, decision: "approved" | "rejected", note = "") =>
    request<LeaveRequest>(`/leave/requests/${id}/decide`, {
      method: "POST",
      body: { decision, note },
    }),
  withdrawLeaveRequest: (id: string, note = "") =>
    request<LeaveRequest>(`/leave/requests/${id}/withdraw`, { method: "POST", body: { note } }),
  studentLeave: (
    params: {
      academic_year_id?: string;
      student_id?: string;
      section_id?: string;
      status?: string;
      from?: string;
      to?: string;
    } = {},
  ) => request<StudentLeaveList>(`/leave/students${qs(params)}`),
  createStudentLeave: (body: StudentLeaveBody) =>
    request<StudentLeaveRequest>("/leave/students", { method: "POST", body }),
  decideStudentLeave: (id: string, decision: "approved" | "rejected", note = "") =>
    request<StudentLeaveRequest>(`/leave/students/${id}/decide`, {
      method: "POST",
      body: { decision, note },
    }),
  withdrawStudentLeave: (id: string, note = "") =>
    request<StudentLeaveRequest>(`/leave/students/${id}/withdraw`, {
      method: "POST",
      body: { note },
    }),
  staffRegister: (month?: string) =>
    request<StaffRegisterView>(`/leave/staff-register${qs({ month })}`),
  // Admissions (Standard stage 3)
  admissionStages: () => request<AdmissionStage[]>("/admissions/stages"),
  createAdmissionStage: (body: StageBody) =>
    request<AdmissionStage>("/admissions/stages", { method: "POST", body }),
  updateAdmissionStage: (id: string, body: StageBody) =>
    request<AdmissionStage>(`/admissions/stages/${id}`, { method: "PUT", body }),
  deleteAdmissionStage: (id: string) =>
    request<void>(`/admissions/stages/${id}`, { method: "DELETE" }),
  admissionSettings: () => request<AdmissionSettings>("/admissions/settings"),
  updateAdmissionSettings: (fee_head_id: string | null) =>
    request<AdmissionSettings>("/admissions/settings", { method: "PUT", body: { fee_head_id } }),
  admissionsBoard: (params: { academic_year_id?: string; class_id?: string; q?: string } = {}) =>
    request<AdmissionsBoard>(`/admissions/board${qs(params)}`),
  applications: (
    params: {
      academic_year_id?: string;
      class_id?: string;
      stage_id?: string;
      q?: string;
      from?: string;
      to?: string;
    } = {},
  ) => request<ApplicationView[]>(`/admissions/applications${qs(params)}`),
  application: (id: string) => request<ApplicationDetail>(`/admissions/applications/${id}`),
  createApplication: (body: ApplicationBody) =>
    request<ApplicationDetail>("/admissions/applications", { method: "POST", body }),
  updateApplication: (id: string, body: ApplicationBody) =>
    request<ApplicationDetail>(`/admissions/applications/${id}`, { method: "PUT", body }),
  deleteApplication: (id: string) =>
    request<void>(`/admissions/applications/${id}`, { method: "DELETE" }),
  moveApplication: (id: string, stage_id: string, note = "") =>
    request<ApplicationDetail>(`/admissions/applications/${id}/move`, {
      method: "POST",
      body: { stage_id, note },
    }),
  moveApplications: (ids: string[], stage_id: string, note = "") =>
    request<BulkMoveResult>("/admissions/applications/move", {
      method: "POST",
      body: { ids, stage_id, note },
    }),
  convertApplication: (
    id: string,
    body: {
      section_id: string;
      roll_no?: number | null;
      admission_date?: string | null;
      student_number?: string | null;
      force?: boolean;
    },
  ) =>
    request<ConversionResult>(`/admissions/applications/${id}/convert`, {
      method: "POST",
      body,
    }),
  downloadOfferLetter: (id: string, lang: string) =>
    download(`/admissions/applications/${id}/offer-letter${qs({ lang })}`),

  // ---- Library (Standard stage 4) ------------------------------------------------------------
  libraryBooks: (params: { q?: string; category?: string; subject?: string } = {}) =>
    request<BookView[]>(`/library/books${qs(params)}`),
  libraryBook: (id: string) => request<BookDetail>(`/library/books/${id}`),
  createBook: (body: BookBody & { accession_nos: string[]; shelf: string }) =>
    request<BookDetail>("/library/books", { method: "POST", body }),
  updateBook: (id: string, body: BookBody) =>
    request<BookDetail>(`/library/books/${id}`, { method: "PUT", body }),
  deleteBook: (id: string) => request<void>(`/library/books/${id}`, { method: "DELETE" }),
  addCopies: (id: string, accession_nos: string[], shelf: string) =>
    request<BookDetail>(`/library/books/${id}/copies`, {
      method: "POST",
      body: { accession_nos, shelf },
    }),
  libraryCopies: (status?: string) => request<CopyView[]>(`/library/copies${qs({ status })}`),
  lookupCopy: (accession_no: string) =>
    request<CopyLookup>(`/library/copies/lookup${qs({ accession_no })}`),
  updateCopy: (id: string, body: { shelf: string; condition: CopyCondition; status: CopyStatus }) =>
    request<LibraryCopy>(`/library/copies/${id}`, { method: "PUT", body }),
  libraryMembers: (params: { kind?: LibraryMemberKind; q?: string } = {}) =>
    request<LibraryMember[]>(`/library/members${qs(params)}`),
  libraryMember: (kind: LibraryMemberKind, id: string) =>
    request<MemberPage>(`/library/members/${kind}/${id}`),
  libraryLoans: (
    params: {
      state?: string;
      member_kind?: LibraryMemberKind;
      member_id?: string;
      from?: string;
      to?: string;
    } = {},
  ) => request<LoanView[]>(`/library/loans${qs(params)}`),
  issueBook: (body: IssueBody) => request<MemberPage>("/library/loans", { method: "POST", body }),
  renewLoan: (id: string) => request<LoanView>(`/library/loans/${id}/renew`, { method: "POST" }),
  returnLoan: (id: string, body: ReturnBody = {}) =>
    request<LoanView>(`/library/loans/${id}/return`, { method: "POST", body }),
  waiveFine: (id: string, amount: number, reason: string) =>
    request<LoanView>(`/library/loans/${id}/waive`, { method: "POST", body: { amount, reason } }),
  settleFine: (id: string) =>
    request<SettleResult>(`/library/loans/${id}/settle`, { method: "POST" }),
  librarySettings: () => request<LibrarySettings>("/library/settings"),
  updateLibrarySettings: (body: LibrarySettings) =>
    request<LibrarySettings>("/library/settings", { method: "PUT", body }),
  libraryStock: () => request<StockRow[]>("/library/stock"),

  // ---- Transport (Standard stage 5) ----------------------------------------------------------
  vehicles: () => request<Vehicle[]>("/transport/vehicles"),
  createVehicle: (body: VehicleBody) =>
    request<Vehicle>("/transport/vehicles", { method: "POST", body }),
  updateVehicle: (id: string, body: VehicleBody) =>
    request<Vehicle>(`/transport/vehicles/${id}`, { method: "PUT", body }),
  deleteVehicle: (id: string) => request<void>(`/transport/vehicles/${id}`, { method: "DELETE" }),
  transportRoutes: () => request<RouteView[]>("/transport/routes"),
  transportRoute: (id: string) => request<RouteDetail>(`/transport/routes/${id}`),
  createTransportRoute: (body: RouteBody) =>
    request<RouteDetail>("/transport/routes", { method: "POST", body }),
  updateTransportRoute: (id: string, body: RouteBody) =>
    request<RouteDetail>(`/transport/routes/${id}`, { method: "PUT", body }),
  deleteTransportRoute: (id: string) =>
    request<void>(`/transport/routes/${id}`, { method: "DELETE" }),
  transportRoster: (id: string, params: { academic_year_id?: string } = {}) =>
    request<RouteRoster>(`/transport/routes/${id}/roster${qs(params)}`),
  transportStudents: (
    params: {
      academic_year_id?: string;
      class_id?: string;
      section_id?: string;
      q?: string;
      without?: boolean;
    } = {},
  ) => request<TransportStudent[]>(`/transport/students${qs(params)}`),
  transportAssignments: (
    params: {
      academic_year_id?: string;
      route_id?: string;
      stop_id?: string;
      section_id?: string;
      student_id?: string;
      open?: boolean;
    } = {},
  ) => request<AssignmentView[]>(`/transport/assignments${qs(params)}`),
  assignTransport: (body: AssignBody) =>
    request<AssignResult>("/transport/assignments", { method: "POST", body }),
  assignTransportBulk: (body: {
    student_ids: string[];
    academic_year_id: string;
    stop_id: string;
    from_date: string;
    amount?: string | number | null;
  }) => request<BulkAssignResult>("/transport/assignments/bulk", { method: "POST", body }),
  updateTransportAssignment: (id: string, body: AssignmentPatch) =>
    request<AssignmentView>(`/transport/assignments/${id}`, { method: "PUT", body }),
  deleteTransportAssignment: (id: string) =>
    request<void>(`/transport/assignments/${id}`, { method: "DELETE" }),
  transportSettings: () => request<TransportSettings>("/transport/settings"),
  updateTransportSettings: (body: TransportSettings) =>
    request<TransportSettings>("/transport/settings", { method: "PUT", body }),

  // ---- Hostel (Standard stage 6) -------------------------------------------------------------
  hostels: () => request<HostelView[]>("/hostel/hostels"),
  hostel: (id: string) => request<HostelDetail>(`/hostel/hostels/${id}`),
  createHostel: (body: HostelBody) =>
    request<HostelDetail>("/hostel/hostels", { method: "POST", body }),
  updateHostel: (id: string, body: HostelBody) =>
    request<HostelDetail>(`/hostel/hostels/${id}`, { method: "PUT", body }),
  deleteHostel: (id: string) => request<void>(`/hostel/hostels/${id}`, { method: "DELETE" }),
  createHostelRoom: (hostelId: string, body: HostelRoomBody) =>
    request<HostelRoom>(`/hostel/hostels/${hostelId}/rooms`, { method: "POST", body }),
  updateHostelRoom: (id: string, body: HostelRoomBody) =>
    request<HostelRoom>(`/hostel/rooms/${id}`, { method: "PUT", body }),
  deleteHostelRoom: (id: string) => request<void>(`/hostel/rooms/${id}`, { method: "DELETE" }),
  hostelBoard: (hostel_id: string, academic_year_id?: string) =>
    request<HostelBoard>(`/hostel/board${qs({ hostel_id, academic_year_id })}`),
  hostelResidents: (
    params: { academic_year_id?: string; hostel_id?: string; class_id?: string; q?: string } = {},
  ) => request<AllocationView[]>(`/hostel/residents${qs(params)}`),
  hostelAllocations: (
    params: {
      academic_year_id?: string;
      hostel_id?: string;
      room_id?: string;
      student_id?: string;
      open?: boolean;
    } = {},
  ) => request<AllocationView[]>(`/hostel/allocations${qs(params)}`),
  allocateBed: (body: AllocateBody) =>
    request<AllocationView>("/hostel/allocations", { method: "POST", body }),
  updateAllocation: (id: string, body: AllocationPatch) =>
    request<AllocationView>(`/hostel/allocations/${id}`, { method: "PUT", body }),
  deleteAllocation: (id: string) =>
    request<void>(`/hostel/allocations/${id}`, { method: "DELETE" }),
  hostelRegister: (
    params: {
      hostel_id?: string;
      student_id?: string;
      kind?: RegisterKind;
      open?: boolean;
      from?: string;
      to?: string;
    } = {},
  ) => request<HostelRegisterEntry[]>(`/hostel/register${qs(params)}`),
  openRegister: (body: HostelRegisterBody) =>
    request<HostelRegisterEntry>("/hostel/register", { method: "POST", body }),
  closeRegister: (id: string, body: { at?: string; notes?: string } = {}) =>
    request<HostelRegisterEntry>(`/hostel/register/${id}/close`, { method: "POST", body }),

  // ---- Inventory (Standard stage 7) ----------------------------------------------------------
  inventoryCategories: () => request<InventoryCategory[]>("/inventory/categories"),
  createInventoryCategory: (body: { name: string; position?: number }) =>
    request<InventoryCategory>("/inventory/categories", { method: "POST", body }),
  deleteInventoryCategory: (id: string) =>
    request<void>(`/inventory/categories/${id}`, { method: "DELETE" }),
  inventoryLocations: () => request<InventoryLocation[]>("/inventory/locations"),
  createInventoryLocation: (body: LocationBody) =>
    request<InventoryLocation>("/inventory/locations", { method: "POST", body }),
  updateInventoryLocation: (id: string, body: LocationBody) =>
    request<InventoryLocation>(`/inventory/locations/${id}`, { method: "PUT", body }),
  deleteInventoryLocation: (id: string) =>
    request<void>(`/inventory/locations/${id}`, { method: "DELETE" }),
  inventoryItems: (
    params: { q?: string; category_id?: string; below_reorder?: boolean; active?: boolean } = {},
  ) => request<ItemView[]>(`/inventory/items${qs(params)}`),
  inventoryItem: (id: string) => request<ItemDetail>(`/inventory/items/${id}`),
  createInventoryItem: (body: ItemBody) =>
    request<ItemDetail>("/inventory/items", { method: "POST", body }),
  updateInventoryItem: (id: string, body: ItemBody) =>
    request<ItemDetail>(`/inventory/items/${id}`, { method: "PUT", body }),
  deleteInventoryItem: (id: string) =>
    request<void>(`/inventory/items/${id}`, { method: "DELETE" }),
  inventoryStock: (params: { item_id?: string; location_id?: string } = {}) =>
    request<InventoryStockRow[]>(`/inventory/stock${qs(params)}`),
  inventoryMovements: (
    params: {
      item_id?: string;
      location_id?: string;
      kind?: string;
      recipient_kind?: string;
      recipient_id?: string;
      from?: string;
      to?: string;
      q?: string;
      limit?: number;
    } = {},
  ) => request<MovementView[]>(`/inventory/movements${qs(params)}`),
  recordMovement: (body: MovementBody) =>
    request<MovementResult>("/inventory/movements", { method: "POST", body }),
  deleteMovement: (id: string) => request<void>(`/inventory/movements/${id}`, { method: "DELETE" }),
  inventoryTransfer: (body: {
    item_id: string;
    from_location_id: string;
    to_location_id: string;
    quantity: string | number;
    moved_on?: string | null;
    notes?: string;
  }) => request<MovementView[]>("/inventory/transfers", { method: "POST", body }),
  inventoryRecipients: (params: { kind?: RecipientKind; q?: string } = {}) =>
    request<InventoryRecipient[]>(`/inventory/recipients${qs(params)}`),
  inventoryAssets: (
    params: { item_id?: string; status?: string; location_id?: string; q?: string } = {},
  ) => request<AssetView[]>(`/inventory/assets${qs(params)}`),
  createAsset: (body: AssetBody) =>
    request<AssetView>("/inventory/assets", { method: "POST", body }),
  updateAsset: (id: string, body: AssetBody) =>
    request<AssetView>(`/inventory/assets/${id}`, { method: "PUT", body }),
  deleteAsset: (id: string) => request<void>(`/inventory/assets/${id}`, { method: "DELETE" }),

  // ---- Directory login (Standard stage 8) ----------------------------------------------------
  authOptions: () => request<AuthOptions>("/auth/options", { auth: false }),
  directorySettings: () => request<DirectorySettings>("/settings/directory"),
  updateDirectorySettings: (body: DirectorySettingsBody) =>
    request<DirectorySettings>("/settings/directory", { method: "PUT", body }),
  testDirectory: (body: DirectorySettingsBody & { username?: string | null }) =>
    request<DirectoryTestResult>("/settings/directory/test", { method: "POST", body }),

  // ---- Read-only API keys (Standard stage 9) -------------------------------------------------
  apiKeys: () => request<ApiKeysView>("/settings/api-keys"),
  createApiKey: (body: ApiKeyBody) =>
    request<CreatedApiKey>("/settings/api-keys", { method: "POST", body }),
  revokeApiKey: (id: string) => request<ApiKey>(`/settings/api-keys/${id}`, { method: "DELETE" }),
  apiKeyCalls: (id: string, limit = 100) =>
    request<ApiKeyCall[]>(`/settings/api-keys/${id}/calls${qs({ limit })}`),

  // Parent app, the school's side
  parentAppStatus: () => request<ParentAppStatus>("/parent-app/status"),
  parentAccess: () => request<GuardianAccessRow[]>("/parent-app/access"),
  parentAccessCode: (guardianId: string) =>
    request<ParentAccessCode>(`/parent-app/access/${guardianId}/code`, {
      method: "POST",
      body: {},
    }),
  parentAccessEnd: (guardianId: string) =>
    request<{ ended: boolean }>(`/parent-app/access/${guardianId}`, { method: "DELETE" }),
  parentNotices: () => request<ParentNotice[]>("/parent-app/notices"),
  createParentNotice: (body: ParentNoticeBody) =>
    request<ParentNotice>("/parent-app/notices", { method: "POST", body }),
  updateParentNotice: (id: string, body: ParentNoticeBody) =>
    request<ParentNotice>(`/parent-app/notices/${id}`, { method: "PATCH", body }),
  publishParentNotice: (id: string) =>
    request<ParentNotice>(`/parent-app/notices/${id}/publish`, { method: "POST", body: {} }),
  withdrawParentNotice: (id: string) =>
    request<ParentNotice>(`/parent-app/notices/${id}/withdraw`, { method: "POST", body: {} }),
  deleteParentNotice: (id: string) =>
    request<void>(`/parent-app/notices/${id}`, { method: "DELETE" }),
  parentConversations: () => request<ParentConversationRow[]>("/parent-app/conversations"),
  parentConversation: (studentId: string, guardianId: string) =>
    request<ParentConversation>(`/parent-app/conversations/${studentId}/${guardianId}`),
  sendParentMessage: (studentId: string, guardianId: string, body: string) =>
    request<ParentMessage>(`/parent-app/conversations/${studentId}/${guardianId}/messages`, {
      method: "POST",
      body: { body },
    }),
  markParentConversationRead: (studentId: string, guardianId: string) =>
    request<unknown>(`/parent-app/conversations/${studentId}/${guardianId}/read`, {
      method: "POST",
      body: {},
    }),
};
