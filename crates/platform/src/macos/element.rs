//! Ventanas de otros programas, a través de la API de Accesibilidad.
//!
//! Cada consulta y cada cambio es un mensaje que atiende la propia aplicación, así que
//! todos llevan un límite de tiempo. Una orden que caduca no se anula: espera en la cola
//! de la aplicación. Por eso solo se le mandan órdenes a la que acaba de responder.

use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::time::Duration;

use gestor_core::Rect;
use objc2_application_services::{
    AXCopyMultipleAttributeOptions, AXError, AXObserver, AXObserverCallback, AXUIElement, AXValue,
    AXValueType,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFRetained, CFRunLoop, CFString, CFType, CGPoint, CGSize,
    kCFRunLoopCommonModes,
};

/// Lo que se espera a una aplicación antes de darla por ocupada. En una que responde,
/// la consulta tarda décimas de milisegundo.
pub(super) const PATIENCE: Duration = Duration::from_millis(50);

unsafe extern "C-unwind" {
    /// Número de una ventana en el sistema. No está documentada, pero es la única forma
    /// de reconocer una ventana y la usan todos los programas de este tipo.
    fn _AXUIElementGetWindow(element: &AXUIElement, number: *mut u32) -> AXError;
}

/// Motivo por el que no se pudo consultar o cambiar una ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    /// La aplicación no responde a tiempo.
    Busy,
    /// Falta el permiso, o no incluye a esa aplicación.
    Denied,
    /// La ventana se cerró o no admite lo que se le pide.
    Failed,
}

/// Lo que hay que saber de una ventana antes de actuar sobre ella.
#[derive(Clone, Copy, Debug)]
pub(super) struct Facts {
    pub frame: Rect,
    /// Es una ventana normal: ni un panel flotante, ni minimizada, ni a pantalla completa.
    pub manageable: bool,
}

/// Una aplicación o una de sus ventanas.
#[derive(Clone)]
pub(super) struct Element(CFRetained<AXUIElement>);

// SAFETY: es solo una referencia a algo que vive en otro proceso, y Accesibilidad admite
// consultas desde cualquier hilo.
unsafe impl Send for Element {}

impl Element {
    fn new(element: CFRetained<AXUIElement>) -> Self {
        let element = Self(element);
        element.set_patience(PATIENCE);
        element
    }

    pub fn application(pid: i32) -> Self {
        Self::new(unsafe { AXUIElement::new_application(pid) })
    }

    /// Elemento que llega con un aviso.
    ///
    /// # Safety
    ///
    /// `element` debe ser válido.
    pub unsafe fn from_notice(element: NonNull<AXUIElement>) -> Self {
        Self::new(unsafe { CFRetained::retain(element) })
    }

    /// Lo que se le espera a partir de ahora, en cada consulta y en cada cambio.
    pub fn set_patience(&self, patience: Duration) {
        unsafe { self.0.set_messaging_timeout(patience.as_secs_f32()) };
    }

    pub fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        let error = unsafe { self.0.pid(NonNull::from(&mut pid)) };
        (error == AXError::Success).then_some(pid)
    }

    /// Número con el que el sistema conoce a la ventana.
    pub fn number(&self) -> Option<u32> {
        let mut number = 0;
        let error = unsafe { _AXUIElementGetWindow(&self.0, &mut number) };
        (error == AXError::Success && number != 0).then_some(number)
    }

    /// Ventana con el foco de esta aplicación, si hay alguna.
    pub fn focused_window(&self) -> Result<Option<Self>, Failure> {
        let focused = self.attribute("AXFocusedWindow")?;
        Ok(focused.and_then(to_element).map(Self::main))
    }

    pub fn windows(&self) -> Result<Vec<Self>, Failure> {
        let Some(list) = self.attribute("AXWindows")?.and_then(to_list) else {
            return Ok(Vec::new());
        };
        Ok(list.iter().filter_map(to_element).collect())
    }

    /// Una hoja, como la de guardar, puede tener el foco, pero se mueve con su ventana.
    pub fn main(self) -> Self {
        let is_sheet =
            self.attribute("AXRole").ok().flatten().and_then(to_text) == Some("AXSheet".to_owned());
        let parent = is_sheet
            .then(|| self.attribute("AXParent").ok().flatten())
            .flatten();
        parent.and_then(to_element).unwrap_or(self)
    }

    pub fn facts(&self) -> Result<Facts, Failure> {
        let [position, size, subrole, minimized, full_screen] = self.attributes([
            "AXPosition",
            "AXSize",
            "AXSubrole",
            "AXMinimized",
            "AXFullScreen",
        ])?;
        let subrole = subrole.and_then(to_text);
        let is_window = matches!(subrole.as_deref(), Some("AXStandardWindow" | "AXDialog"));
        Ok(Facts {
            frame: to_rect(position, size).ok_or(Failure::Failed)?,
            manageable: is_window && !is_true(minimized) && !is_true(full_screen),
        })
    }

    pub fn frame(&self) -> Result<Rect, Failure> {
        let [position, size] = self.attributes(["AXPosition", "AXSize"])?;
        to_rect(position, size).ok_or(Failure::Failed)
    }

    pub fn is_resizable(&self) -> Result<bool, Failure> {
        let mut settable = 0;
        let error = unsafe {
            let name = CFString::from_static_str("AXSize");
            self.0
                .is_attribute_settable(&name, NonNull::from(&mut settable))
        };
        check(error).map(|()| settable != 0)
    }

    pub fn move_to(&self, x: i32, y: i32) -> Result<(), Failure> {
        let position = pack(CGPoint::new(x.into(), y.into()))?;
        self.set("AXPosition", &position)
    }

    pub fn resize(&self, width: i32, height: i32) -> Result<(), Failure> {
        let size = pack(CGSize::new(width.into(), height.into()))?;
        self.set("AXSize", &size)
    }

    /// Modo que activan VoiceOver y otras utilidades. Con él, muchas aplicaciones animan
    /// por su cuenta cada cambio de sus ventanas.
    pub fn is_enhanced(&self) -> Result<bool, Failure> {
        self.attribute(ENHANCED).map(is_true)
    }

    pub fn set_enhanced(&self, enhanced: bool) {
        // Aunque se cambie, algunas aplicaciones contestan que no lo admiten.
        let _ = self.set(ENHANCED, CFBoolean::new(enhanced));
    }

    /// Un atributo, o `None` si no lo tiene.
    fn attribute(&self, name: &'static str) -> Result<Option<CFRetained<CFType>>, Failure> {
        let mut value: *const CFType = null();
        let name = CFString::from_static_str(name);
        let error = unsafe {
            self.0
                .copy_attribute_value(&name, NonNull::from(&mut value))
        };
        if matches!(error, AXError::NoValue | AXError::AttributeUnsupported) {
            return Ok(None);
        }
        check(error)?;
        Ok(NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) }))
    }

    /// Varios atributos con una sola consulta. Los que no tenga quedan vacíos.
    fn attributes<const N: usize>(
        &self,
        names: [&'static str; N],
    ) -> Result<[Option<CFRetained<CFType>>; N], Failure> {
        let names = CFArray::from_retained_objects(&names.map(CFString::from_static_str));
        let mut values: *const CFArray = null();
        check(unsafe {
            self.0.copy_multiple_attribute_values(
                names.as_opaque(),
                AXCopyMultipleAttributeOptions(0),
                NonNull::from(&mut values),
            )
        })?;
        let values = NonNull::new(values.cast_mut()).ok_or(Failure::Failed)?;
        // SAFETY: la lista solo contiene objetos de Core Foundation.
        let values: CFRetained<CFArray<CFType>> =
            unsafe { CFRetained::cast_unchecked(CFRetained::from_raw(values)) };
        Ok(std::array::from_fn(|index| values.get(index)))
    }

    fn set(&self, name: &'static str, value: &CFType) -> Result<(), Failure> {
        let name = CFString::from_static_str(name);
        check(unsafe { self.0.set_attribute_value(&name, value) })
    }
}

const ENHANCED: &str = "AXEnhancedUserInterface";

/// Suscripción a los avisos de una aplicación. Llegan al hilo principal mientras exista.
pub(super) struct Notices(CFRetained<AXObserver>);

impl Notices {
    pub fn subscribe(
        pid: i32,
        names: &[&'static str],
        callback: AXObserverCallback,
    ) -> Result<Self, Failure> {
        let mut observer: *mut AXObserver = null_mut();
        check(unsafe { AXObserver::create(pid, callback, NonNull::from(&mut observer)) })?;
        let observer = NonNull::new(observer).ok_or(Failure::Failed)?;
        let observer = unsafe { CFRetained::from_raw(observer) };
        let application = Element::application(pid);
        for name in names {
            let name = CFString::from_static_str(name);
            check(unsafe {
                observer.add_notification(&application.0, &name, null_mut::<c_void>())
            })?;
        }
        let source = unsafe { observer.run_loop_source() };
        if let Some(main) = CFRunLoop::main() {
            main.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        }
        Ok(Self(observer))
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        unsafe { self.0.run_loop_source() }.invalidate();
    }
}

fn check(error: AXError) -> Result<(), Failure> {
    match error {
        AXError::Success => Ok(()),
        AXError::CannotComplete => Err(Failure::Busy),
        AXError::APIDisabled => Err(Failure::Denied),
        _ => Err(Failure::Failed),
    }
}

/// Valores que Accesibilidad envuelve en un `AXValue`.
trait Packed: Copy + Default {
    const KIND: AXValueType;
}

impl Packed for CGPoint {
    const KIND: AXValueType = AXValueType::CGPoint;
}

impl Packed for CGSize {
    const KIND: AXValueType = AXValueType::CGSize;
}

fn pack<T: Packed>(value: T) -> Result<CFRetained<AXValue>, Failure> {
    unsafe { AXValue::new(T::KIND, NonNull::from(&value).cast()) }.ok_or(Failure::Failed)
}

fn unpack<T: Packed>(value: CFRetained<CFType>) -> Option<T> {
    let value = value.downcast::<AXValue>().ok()?;
    let mut result = T::default();
    // Si es de otro tipo, como un error, no escribe nada y devuelve `false`.
    unsafe { value.value(T::KIND, NonNull::from(&mut result).cast()) }.then_some(result)
}

fn to_rect(position: Option<CFRetained<CFType>>, size: Option<CFRetained<CFType>>) -> Option<Rect> {
    let position: CGPoint = unpack(position?)?;
    let size: CGSize = unpack(size?)?;
    Some(Rect::new(
        position.x.round() as i32,
        position.y.round() as i32,
        size.width.round() as i32,
        size.height.round() as i32,
    ))
}

fn to_element(value: CFRetained<CFType>) -> Option<Element> {
    value.downcast().ok().map(Element::new)
}

fn to_list(value: CFRetained<CFType>) -> Option<CFRetained<CFArray<CFType>>> {
    let list = value.downcast::<CFArray>().ok()?;
    // SAFETY: Accesibilidad solo devuelve listas de objetos de Core Foundation.
    Some(unsafe { CFRetained::cast_unchecked(list) })
}

fn to_text(value: CFRetained<CFType>) -> Option<String> {
    value
        .downcast::<CFString>()
        .ok()
        .map(|text| text.to_string())
}

fn is_true(value: Option<CFRetained<CFType>>) -> bool {
    value
        .and_then(|value| value.downcast::<CFBoolean>().ok())
        .is_some_and(|value| value.as_bool())
}
