#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i32, count)]
        type Backend = super::BackendRust;

        #[qinvokable]
        fn increment(self: Pin<&mut Backend>);
    }
}

use core::pin::Pin;

#[derive(Default)]
pub struct BackendRust {
    count: i32,
}

impl qobject::Backend {
    pub fn increment(self: Pin<&mut Self>) {
        let next = *self.count() + 1;
        self.set_count(next);
    }
}
