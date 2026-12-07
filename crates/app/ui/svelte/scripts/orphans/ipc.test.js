// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

import { expect, test } from 'bun:test';
import { registeredCommands } from './ipc.js';

test('IPC inventory includes qualified feature-gated commands only from wired handlers', async () => {
  const main = `
    fn main() {
      let render = render_commands::handler();
      let unused = unused_commands::handler();
      let local: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![local_command];
      let unused_local = tauri::generate_handler![unwired_local_command];
      tauri::Builder::default().invoke_handler(move |invoke| {
        if render_commands::handles(invoke.message.command()) {
          render(invoke)
        } else if catalog_commands::handles(invoke.message.command()) {
          catalog_commands::handler()(invoke)
        } else if is_local(invoke.message.command()) {
          local(invoke)
        } else {
          tauri::generate_handler![
            crate::app::status,
            #[cfg(all(feature = "gpu", feature = "export"))]
            crate::app::native_preview,
          ](invoke)
        }
      });
    }
  `;
  const libraries = {
    render_commands: `
      pub fn owns_command(command: &str) -> bool {
        match command {
          "open_render_session" => true,
          #[cfg(feature = "export")]
          "close_render_session" => true,
          _ => false,
        }
      }
      pub fn handler() -> impl Fn(Invoke) -> bool {
        // A bracket in a comment must not close the macro: ]
        tauri::generate_handler![
          render::open_render_session,
          #[cfg(feature = "export")]
          render::close_render_session,
        ]
      }
      fn unused() { tauri::generate_handler![unwired_render_command] }
    `,
    catalog_commands: `
      pub fn owns_command(command: &str) -> bool {
        matches!(command, "library_status")
      }
      pub fn handler() -> impl Fn(Invoke) -> bool {
        tauri::generate_handler![catalog::library_status]
      }
    `,
  };
  const commands = await registeredCommands(main, async (name) => {
    if (!(name in libraries)) throw new Error(`Unwired crate scanned: ${name}`);
    return libraries[name];
  });
  expect(commands.sort()).toEqual([
    'close_render_session',
    'library_status',
    'local_command',
    'native_preview',
    'open_render_session',
    'status',
  ]);
});

test('IPC inventory rejects registered domain commands missing from dispatch routing', async () => {
  const main = 'builder.invoke_handler(domain_commands::handler())';
  const library = `
    pub fn handler() -> impl Fn(Invoke) -> bool {
      tauri::generate_handler![domain::registered_command]
    }
    pub fn owns_command(command: &str) -> bool {
      match command { "unregistered_command" => true, _ => false }
    }
  `;
  await expect(registeredCommands(main, async () => library)).rejects.toThrow(
    'IPC routing mismatch in domain_commands: unrouted [registered_command], unregistered [unregistered_command]',
  );
});
