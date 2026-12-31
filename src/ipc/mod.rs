pub mod named_pipe;

pub use named_pipe::{
    AppStatusDto, CaptureResultDto, GroupStatusDto, IpcHost, NamedPipeIpcServer,
    SourceStatusDto, IPC_BROADCAST_INTERVAL_MS, PIPE_FULL_PATH, PIPE_NAME,
};
