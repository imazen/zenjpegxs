//! Stage-level access for upstream fixtures. All computation stays in the actual
//! product modules; these functions only adapt views and retained state.
mod api;
mod colour;
mod counts;
mod entropy;
mod format;
mod forward;
mod inverse;
mod legacy;
mod packet;
mod parsing;
mod topology;
mod vlc;
