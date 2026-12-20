#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use oz_complex_word_translator::single_instance::InstanceGuard;

fn main() {
    let Some(_guard) = InstanceGuard::acquire("Local\\OzComplexWordTranslatorMutex") else {
        return;
    };
}
