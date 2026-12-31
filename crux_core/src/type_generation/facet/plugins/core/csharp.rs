//! C#: the `ICoreBridge` interface and the `Core` class.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::csharp::write_serialize_value,
        code::{Code, code},
        csharp::{CSharp, code, render_type},
        indent::IndentWrite,
    },
    reflection::format::Format,
};

use super::{
    super::{generates_namespace, qualify_for_namespace},
    AppMeta, BoltFfi, CoreEffect,
};

/// `app` refers to the event and the view model as `config`'s module does.
pub(super) fn emit(
    w: &mut dyn IndentWrite,
    effect: &CoreEffect<'_>,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<()> {
    let bridge = bridge();
    // The one-argument constructor is only correct when `FfiBridge` is written
    // beside the module, which is what naming the C# bindings asks for.
    let bridged = ffi.filter(|ffi| ffi.csharp_ffi().is_some());
    let core = core(effect, app, config, bridged)?;

    code! {

        $bridge

        $core
    }
    .write(w)
}

/// `FfiBridge`, the `ICoreBridge` over `BoltFFI`'s class, for its own file in the
/// generated namespace.
pub(super) fn ffi_bridge(class: &str) -> Code {
    let class = Code::raw(class);
    let event = code::escape_identifier("event");

    code! {
        /// <summary>
        /// The generated <c>ICoreBridge</c>, implemented over BoltFFI's
        /// <c>«class»</c>: bytes in, bytes out, nothing else. It is the only
        /// generated type that knows the Rust core exists — pass a fake to
        /// <c>Core(ICoreBridge, IEffectHandler)</c> instead for tests.
        ///
        /// Disposing an <c>FfiBridge</c> releases the core it wraps.
        /// </summary>
        public sealed class FfiBridge : ICoreBridge, IDisposable
        {
            private readonly $class _ffi = new();

            public byte[] Update(byte[] $event) => _ffi.Update($event);

            public byte[] Resolve(uint id, byte[] output) => _ffi.Resolve(id, output);

            public byte[] View() => _ffi.View();

            public void Dispose() => _ffi.Dispose();
        }
    }
}

fn bridge() -> Code {
    let event = code::escape_identifier("event");

    code! {
        /// <summary>
        /// The core's FFI surface, as bytes. Implement it around the bindings your
        /// Rust crate exports, or with a fake for tests.
        ///
        /// Each method throws if the core reports an error. <c>Core.Update</c>
        /// throws an exception from <c>Update</c> to its caller. <c>Core</c> treats
        /// an exception from <c>Resolve</c> or <c>View</c> as fatal.
        /// </summary>
        public interface ICoreBridge
        {
            byte[] Update(byte[] $event);
            byte[] Resolve(uint id, byte[] output);
            byte[] View();
        }
    }
}

/// The types used in the handler API that are visible to the `Core`, in the
/// form used by the `Core`.
struct HandlerApi {
    /// The effect enum.
    effect_type: Code,
    /// `IEffectHandler`.
    handler: Code,
    /// `EffectDispatcher`.
    dispatcher: Code,
}

impl HandlerApi {
    fn new(effect: &CoreEffect<'_>, config: &CodeGeneratorConfig) -> Self {
        let spell = |name: &str| {
            Code::raw(qualify_for_namespace::<CSharp>(
                name,
                &effect.name.namespace,
                config,
                render_type,
            ))
        };
        let effect_type = if generates_namespace(config, &effect.name.namespace) {
            let ns = code::namespace_name(config.module_name());
            let effect = code::type_name(&effect.name.name);
            code! { $ns.$effect }
        } else {
            spell(&effect.name.name)
        };
        Self {
            effect_type,
            handler: spell("IEffectHandler"),
            dispatcher: spell("EffectDispatcher"),
        }
    }
}

fn core(
    effect: &CoreEffect<'_>,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<Code> {
    let HandlerApi {
        effect_type,
        handler,
        dispatcher,
    } = HandlerApi::new(effect, config);
    let render = Code::raw(effect.render_variant);
    let view_model = code::render_type(&Format::TypeName(app.view_model.clone()), config);
    let view_property = view_property(&render, &view_model);
    let ffi_constructor = ffi.map(|ffi| ffi_constructor(ffi.class_name(), &handler));
    let render_record = code::variant_record_name(&effect.name.name, effect.render_variant);
    let methods = methods(app, config, &effect_type, &render_record, &view_model)?;
    let call_bridge = call_bridge_method();

    Ok(code! {
        /// <summary>
        /// The shell's side of the core: it serializes events, dispatches the
        /// requests that come back, and resolves them through the bridge.
        ///
        /// <c>«render»</c> is handled here, so an <c>IEffectHandler</c> need not
        /// implement it. <c>PropertyChanged</c> may be raised on a thread-pool
        /// thread after an asynchronous request, so marshal to your UI thread in
        /// the handler.
        /// </summary>
        public sealed class Core : INotifyPropertyChanged
        {
            private readonly ICoreBridge _bridge;
            private readonly $dispatcher _dispatcher;
            private $view_model _view;

            public event PropertyChangedEventHandler? PropertyChanged;

            $view_property

            public Core(ICoreBridge bridge, $handler handler)
            {
                _bridge = bridge;
                _view = ReadView();
                _dispatcher = new $dispatcher(handler, (id, bytes) => Process(CallBridge(() => _bridge.Resolve(id, bytes))));
            }

            $ffi_constructor

            $methods

            $call_bridge
        }
    })
}

/// The helper for the bridge calls that `Core` makes when a request is resolved.
/// The dispatcher discards the task of a request, and an exception with it.
/// `CallBridge` therefore throws the exception on a thread-pool thread too, where
/// it is unhandled. That stops the process, and `AppDomain.UnhandledException`
/// gets the exception first.
fn call_bridge_method() -> Code {
    code! {
        private static byte[] CallBridge(Func<byte[]> call)
        {
            try
            {
                return call();
            }
            catch (Exception error)
            {
                var captured = System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(error);
                System.Threading.ThreadPool.QueueUserWorkItem(_ => captured.Throw());
                throw;
            }
        }
    }
}

/// The one-argument constructor that builds the generated `FfiBridge`, so a
/// shell that uses the `BoltFFI` bindings never names a bridge at all.
fn ffi_constructor(class: &str, handler: &Code) -> Code {
    let class = Code::raw(class);

    code! {
        /// <summary>
        /// Build a <c>Core</c> over the <c>«class»</c> exported by the Rust crate — the
        /// shell writes the handler and never sees the bridge.
        /// </summary>
        public Core($handler handler) : this(new FfiBridge(), handler) {}
    }
}

/// `View` is a property rather than an auto-property so that replacing it
/// raises `PropertyChanged`, which is how a shell learns the core rendered.
fn view_property(render: &Code, view_model: &Code) -> Code {
    code! {
        /// <summary>
        /// The view model as of the last <c>«render»</c>.
        /// </summary>
        public $view_model View
        {
            get => _view;
            private set
            {
                _view = value;
                PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(View)));
            }
        }
    }
}

/// The methods of `Core`. `effect_type` is the effect enum, in the form used by
/// the `Core`, and `render_record` is the record of its render variant.
fn methods(
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    effect_type: &Code,
    render_record: &Code,
    view_model: &Code,
) -> io::Result<Code> {
    let ns = code::namespace_name(config.module_name());
    let event_format = Format::TypeName(app.event.clone());
    let event_type = code::render_type(&event_format, config);
    let event = code::escape_identifier("event");
    let serialize_event =
        Code::from_writer(|w| write_serialize_value(w, event.as_str(), &event_format, config))?;
    // A C-style enum keeps its bincode entry points in a companion static
    // class, exactly as the bincode emitter spells it.
    let view_model_bincode = if config.is_unit_enum(&app.view_model) {
        view_model.with_suffix("Bincode")
    } else {
        view_model.clone()
    };

    Ok(code! {
        /// <summary>
        /// Send an event to the core and run the loop it starts.
        /// </summary>
        public void Update($event_type $event)
        {
            var serializer = new BincodeSerializer();
            $serialize_event
            Process(_bridge.Update(serializer.GetBytes()));
        }

        /// <summary>
        /// Serialized requests, as returned by the bridge or pushed by the effect router.
        /// </summary>
        public void Process(byte[] bytes)
        {
            if (bytes.Length == 0) { return; }
            Process($ns.Requests.BincodeDeserialize(bytes).Value);
        }

        public void Process(IReadOnlyList<$ns.Request> requests)
        {
            foreach (var request in requests)
            {
                if (request.Effect is $effect_type.$render_record)
                {
                    View = ReadView();
                    continue;
                }
                _dispatcher.Dispatch(request);
            }
        }

        private $view_model ReadView() => $view_model_bincode.BincodeDeserialize(CallBridge(_bridge.View));
    })
}
