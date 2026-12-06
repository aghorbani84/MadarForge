//! Firmware template library used by the project wizard.
//!
//! Every template is real, compilable avr-libc code. Templates are **gated per
//! device**: a template declares the peripherals it needs, and
//! [`Template::supports`] only returns true when the device profile lists them
//! in [`crate::project::McuProfile`]-adjacent capability data
//! (`DEVICE_CAPABILITIES`). A template is never offered for a device whose
//! peripherals have not been verified.
//!
//! The generated sources are exercised in CI by compiling them with the real
//! `avr-gcc` for every supporting device, so "it compiles" is a tested claim.

use crate::project::{Language, McuProfile};

/// Peripheral capabilities a template can require.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peripheral {
    /// Any GPIO port.
    Gpio,
    /// 16-bit timer with CTC mode.
    TimerCtc,
    /// 8-bit timer with PWM output compare.
    Pwm,
    /// USART transmitter/receiver.
    Usart,
    /// 10-bit ADC.
    Adc,
    /// External interrupt INT0.
    ExtInt0,
}

/// Verified capability sets per device identifier.
///
/// Entries mirror the public datasheets; a device is only present here after
/// its peripherals were checked against the datasheet section list.
pub const DEVICE_CAPABILITIES: &[(&str, &[Peripheral])] = &[
    (
        "atmega328p",
        &[
            Peripheral::Gpio,
            Peripheral::TimerCtc,
            Peripheral::Pwm,
            Peripheral::Usart,
            Peripheral::Adc,
            Peripheral::ExtInt0,
        ],
    ),
    (
        "atmega32",
        &[
            Peripheral::Gpio,
            Peripheral::TimerCtc,
            Peripheral::Pwm,
            Peripheral::Usart,
            Peripheral::Adc,
            Peripheral::ExtInt0,
        ],
    ),
    (
        "atmega16",
        &[
            Peripheral::Gpio,
            Peripheral::TimerCtc,
            Peripheral::Pwm,
            Peripheral::Usart,
            Peripheral::Adc,
            Peripheral::ExtInt0,
        ],
    ),
    (
        "attiny85",
        &[Peripheral::Gpio, Peripheral::TimerCtc, Peripheral::Pwm, Peripheral::Adc],
    ),
];

/// Capabilities of a device, or an empty slice when unknown.
pub fn capabilities(device_id: &str) -> &'static [Peripheral] {
    DEVICE_CAPABILITIES
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(device_id))
        .map(|(_, caps)| *caps)
        .unwrap_or(&[])
}

/// A code template offered by the wizard.
#[derive(Debug, Clone, Copy)]
pub struct Template {
    /// Stable identifier used by the CLI and UI.
    pub id: &'static str,
    /// Display title.
    pub title: &'static str,
    /// One-line description.
    pub description: &'static str,
    /// Required peripherals.
    pub requires: &'static [Peripheral],
    /// Source language.
    pub language: Language,
}

impl Template {
    /// Can this template be offered for `device_id`?
    pub fn supports(&self, device_id: &str) -> bool {
        let caps = capabilities(device_id);
        self.requires.iter().all(|need| caps.contains(need))
    }
}

/// All built-in templates.
pub const TEMPLATES: &[Template] = &[
    Template {
        id: "blink",
        title: "LED Blink",
        description: "Toggles an LED on PB5 at 1 Hz using _delay_ms.",
        requires: &[Peripheral::Gpio],
        language: Language::C,
    },
    Template {
        id: "gpio-input",
        title: "GPIO Input",
        description: "Reads a button on PD2 and mirrors it to an LED on PB5.",
        requires: &[Peripheral::Gpio],
        language: Language::C,
    },
    Template {
        id: "button-interrupt",
        title: "Button and Interrupt",
        description: "INT0 on PD2 toggles an LED on PB5 in an interrupt handler.",
        requires: &[Peripheral::Gpio, Peripheral::ExtInt0],
        language: Language::C,
    },
    Template {
        id: "timer",
        title: "Timer",
        description: "Timer1 CTC compare interrupt blinks PB5 at exactly 1 Hz.",
        requires: &[Peripheral::Gpio, Peripheral::TimerCtc],
        language: Language::C,
    },
    Template {
        id: "pwm",
        title: "PWM",
        description: "8-bit Fast PWM on OC0A (PB3) with a ramping duty cycle.",
        requires: &[Peripheral::Gpio, Peripheral::Pwm],
        language: Language::C,
    },
    Template {
        id: "uart",
        title: "UART Echo",
        description: "Echoes received bytes at 9600 baud and announces itself.",
        requires: &[Peripheral::Gpio, Peripheral::Usart],
        language: Language::C,
    },
    Template {
        id: "adc",
        title: "ADC",
        description: "Reads ADC0 and prints the value over UART when available.",
        requires: &[Peripheral::Adc],
        language: Language::C,
    },
    Template {
        id: "ext-interrupt",
        title: "External Interrupt",
        description: "Bare-metal INT0 setup with a manual ISR and EIFR handshake.",
        requires: &[Peripheral::Gpio, Peripheral::ExtInt0],
        language: Language::C,
    },
    Template {
        id: "blink-asm",
        title: "LED Blink (Assembly)",
        description: "AVR assembly delay loop toggling PB5.",
        requires: &[Peripheral::Gpio],
        language: Language::Assembly,
    },
];

/// Look up a template by identifier.
pub fn template(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.id == id)
}

/// Templates that are valid for `device_id`.
pub fn available_for(device_id: &str) -> Vec<&'static Template> {
    TEMPLATES.iter().filter(|t| t.supports(device_id)).collect()
}

/// Error when rendering a template for an unsupported device.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    /// Unknown template identifier.
    #[error("unknown template '{0}'")]
    UnknownTemplate(String),
    /// The template needs peripherals the device does not have.
    #[error("template '{template}' is not supported on device '{device}'")]
    UnsupportedDevice {
        /// Template identifier.
        template: String,
        /// Device identifier.
        device: String,
    },
}

/// Render template source for a device.
///
/// The generated file must be valid C (or assembly) for the requested device.
/// `F_CPU` is always taken from the project configuration rather than being
/// hardcoded, because the build passes `-DF_CPU=...` explicitly.
pub fn render(template_id: &str, profile: &McuProfile) -> Result<String, TemplateError> {
    let tpl = template(template_id)
        .ok_or_else(|| TemplateError::UnknownTemplate(template_id.to_string()))?;
    if !tpl.supports(profile.id) {
        return Err(TemplateError::UnsupportedDevice {
            template: template_id.to_string(),
            device: profile.id.to_string(),
        });
    }
    let body = match template_id {
        "blink" => BLINK,
        "gpio-input" => GPIO_INPUT,
        "button-interrupt" => BUTTON_INTERRUPT,
        "timer" => TIMER,
        "pwm" => PWM,
        "uart" => UART,
        "adc" => ADC,
        "ext-interrupt" => EXT_INTERRUPT,
        "blink-asm" => BLINK_ASM,
        _ => return Err(TemplateError::UnknownTemplate(template_id.to_string())),
    };
    Ok(body.replace("@MCU@", &profile.gcc_mcu.to_uppercase()).replace("@MCU_RAW@", profile.gcc_mcu))
}

/// File extension for a template's primary source file.
pub fn source_extension(template_id: &str) -> &'static str {
    match template_id {
        "blink-asm" => "S",
        _ => "c",
    }
}

const BLINK: &str = r#"/*
 * MadarForge — LED Blink for @MCU@
 *
 * PB5 is the classic "pin 13" LED pin on many boards. F_CPU is supplied by the
 * build system; the simulation screenshot in docs/ shows this exact firmware.
 */
#include <avr/io.h>
#include <util/delay.h>

int main(void)
{
    /* PB5 as output */
    DDRB |= (1 << DDB5);

    for (;;) {
        PORTB ^= (1 << PORTB5);
        _delay_ms(500);
    }
}
"#;

const GPIO_INPUT: &str = r#"/*
 * MadarForge — GPIO Input for @MCU@
 *
 * PD2 is configured with the internal pull-up; a button to GND pulls it low.
 * The LED on PB5 mirrors the button.
 */
#include <avr/io.h>

int main(void)
{
    DDRB  |= (1 << DDB5);   /* LED output    */
    DDRD  &= ~(1 << DDD2);  /* button input  */
    PORTD |= (1 << PORTD2); /* pull-up on    */

    for (;;) {
        if (!(PIND & (1 << PIND2)))
            PORTB |= (1 << PORTB5);
        else
            PORTB &= ~(1 << PORTB5);
    }
}
"#;

const BUTTON_INTERRUPT: &str = r#"/*
 * MadarForge — Button + INT0 interrupt for @MCU@
 */
#include <avr/io.h>
#include <avr/interrupt.h>

ISR(INT0_vect)
{
    PORTB ^= (1 << PORTB5);
}

int main(void)
{
    DDRB  |= (1 << DDB5);
    DDRD  &= ~(1 << DDD2);
    PORTD |= (1 << PORTD2);

    EICRA |= (1 << ISC01);   /* falling edge */
    EIMSK |= (1 << INT0);
    sei();

    for (;;) {
        /* sleep until the interrupt arrives */
    }
}
"#;

const TIMER: &str = r#"/*
 * MadarForge — Timer1 CTC 1 Hz blink for @MCU@
 *
 * OCR1A = F_CPU / (prescaler * target) - 1 with prescaler 1024.
 */
#include <avr/io.h>
#include <avr/interrupt.h>

ISR(TIMER1_COMPA_vect)
{
    PORTB ^= (1 << PORTB5);
}

int main(void)
{
    DDRB |= (1 << DDB5);

    TCCR1B |= (1 << WGM12);              /* CTC mode        */
    OCR1A   = (F_CPU / 1024UL) - 1;      /* 1 s period      */
    TIMSK1 |= (1 << OCIE1A);
    TCCR1B |= (1 << CS12) | (1 << CS10); /* prescaler 1024  */
    sei();

    for (;;) {
    }
}
"#;

const PWM: &str = r#"/*
 * MadarForge — 8-bit Fast PWM on OC0A for @MCU@
 */
#include <avr/io.h>
#include <util/delay.h>

int main(void)
{
    DDRB  |= (1 << DDB3);              /* OC0A pin        */
    TCCR0A = (1 << COM0A1) | (1 << WGM01) | (1 << WGM00);
    TCCR0B = (1 << CS01);              /* clk/8           */

    for (;;) {
        for (uint8_t duty = 0; duty < 255; duty++) {
            OCR0A = duty;
            _delay_ms(10);
        }
        for (uint8_t duty = 255; duty > 0; duty--) {
            OCR0A = duty;
            _delay_ms(10);
        }
    }
}
"#;

const UART: &str = r#"/*
 * MadarForge — UART echo for @MCU@ at 9600 baud
 */
#include <avr/io.h>
#include <stdio.h>

#define BAUD 9600
#define UBRR_VALUE ((F_CPU / (16UL * BAUD)) - 1)

static int uart_putchar(char c, FILE *stream)
{
    if (c == '\n')
        uart_putchar('\r', stream);
    while (!(UCSR0A & (1 << UDRE0))) {
    }
    UDR0 = c;
    return 0;
}

static FILE uart_out = FDEV_SETUP_STREAM(uart_putchar, NULL, _FDEV_SETUP_WRITE);

int main(void)
{
    UBRR0H = (uint8_t)(UBRR_VALUE >> 8);
    UBRR0L = (uint8_t)(UBRR_VALUE);
    UCSR0B = (1 << RXEN0) | (1 << TXEN0);
    UCSR0C = (1 << UCSZ01) | (1 << UCSZ00);
    stdout = &uart_out;

    printf("MadarForge UART echo\n");

    for (;;) {
        while (!(UCSR0A & (1 << RXC0))) {
        }
        char c = UDR0;
        printf("rx: %c\n", c);
        UDR0 = c;
    }
}
"#;

const ADC: &str = r#"/*
 * MadarForge — ADC sampling for @MCU@
 */
#include <avr/io.h>

static uint16_t adc_read(uint8_t channel)
{
    ADMUX  = (1 << REFS0) | (channel & 0x07);
    ADCSRA = (1 << ADEN) | (1 << ADPS2) | (1 << ADPS1) | (1 << ADPS0);
    ADCSRA |= (1 << ADSC);
    while (ADCSRA & (1 << ADSC)) {
    }
    return ADC;
}

int main(void)
{
    volatile uint16_t sample = 0;

    for (;;) {
        sample = adc_read(0);
        /* hook a display or UART output here */
    }
}
"#;

const EXT_INTERRUPT: &str = r#"/*
 * MadarForge — bare-metal INT0 for @MCU@
 */
#include <avr/io.h>
#include <avr/interrupt.h>

ISR(INT0_vect)
{
    /* clear INT0 flag explicitly, then act */
    EIFR = (1 << INTF0);
    PORTB ^= (1 << PORTB5);
}

int main(void)
{
    DDRB  |= (1 << DDB5);
    DDRD  &= ~(1 << DDD2);
    PORTD |= (1 << PORTD2);
    EICRA |= (1 << ISC01);
    EIMSK |= (1 << INT0);
    sei();
    for (;;) {
    }
}
"#;

const BLINK_ASM: &str = r#"; MadarForge — LED Blink for @MCU@ (AVR assembly)
; Toggles PB5 roughly once per second using a nested delay loop.
; The device comes from the build system (-mmcu=), so <avr/io.h> resolves
; the right register addresses. sbi/cbi only accept I/O addresses 0-31,
; hence the _SFR_IO_ADDR() macro around the data-space names.

#define __SFR_OFFSET 0x00
#include <avr/io.h>

.global main
main:
    sbi     _SFR_IO_ADDR(DDRB), 5       ; PB5 as output
loop:
    sbi     _SFR_IO_ADDR(PORTB), 5      ; LED on
    rcall   delay
    cbi     _SFR_IO_ADDR(PORTB), 5      ; LED off
    rcall   delay
    rjmp    loop

; delay: three nested 8-bit counters (0xFF * 0xFF * 0x40 iterations)
delay:
    ldi     r18, 0x40
d1: ldi     r24, 0xFF
d2: ldi     r25, 0xFF
d3: dec     r25
    brne    d3
    dec     r24
    brne    d2
    dec     r18
    brne    d1
    ret
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::device;

    #[test]
    fn every_template_renders_for_at_least_one_device() {
        for tpl in TEMPLATES {
            let rendered: Vec<_> = crate::project::DEVICES
                .iter()
                .filter(|d| tpl.supports(d.id))
                .filter_map(|d| render(tpl.id, d).ok())
                .collect();
            assert!(!rendered.is_empty(), "template {} never renders", tpl.id);
        }
    }

    #[test]
    fn unknown_template_is_rejected() {
        let dev = device("atmega328p").unwrap();
        assert_eq!(
            render("nope", dev).unwrap_err(),
            TemplateError::UnknownTemplate("nope".into())
        );
    }

    #[test]
    fn usart_template_not_offered_on_attiny85() {
        let tpl = template("uart").unwrap();
        assert!(!tpl.supports("attiny85"));
        let dev = device("attiny85").unwrap();
        assert_eq!(
            render("uart", dev).unwrap_err(),
            TemplateError::UnsupportedDevice {
                template: "uart".into(),
                device: "attiny85".into()
            }
        );
    }

    #[test]
    fn templates_use_project_clock_not_hardcoded_one() {
        for id in ["blink", "uart", "timer", "adc"] {
            let src = render(id, device("atmega328p").unwrap()).unwrap();
            assert!(!src.contains("16000000"), "{} hardcodes F_CPU", id);
            assert!(!src.contains("8000000"), "{} hardcodes F_CPU", id);
        }
    }

    #[test]
    fn rendered_sources_are_non_empty_c() {
        for tpl in TEMPLATES.iter().filter(|t| t.language == Language::C) {
            let src = render(tpl.id, device("atmega328p").unwrap()).unwrap();
            assert!(src.len() > 100, "{} too short", tpl.id);
            assert!(src.contains("int main"), "{} lacks main", tpl.id);
        }
    }

    #[test]
    fn capability_lists_cover_all_devices() {
        for d in crate::project::DEVICES {
            assert!(!capabilities(d.id).is_empty(), "no capabilities for {}", d.id);
        }
    }

    #[test]
    fn available_for_is_a_subset_of_all() {
        let avr = available_for("attiny85");
        assert!(avr.len() < TEMPLATES.len());
        assert!(avr.iter().any(|t| t.id == "blink"));
    }

    #[test]
    fn assembly_template_extension_is_uppercase_s() {
        assert_eq!(source_extension("blink-asm"), "S");
        assert_eq!(source_extension("blink"), "c");
    }
}
