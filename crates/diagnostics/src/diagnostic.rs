use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};

use crate::{Ending, SourceFile, Span};

/// Why a program was rejected or stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Apache Groovy would reject the program too.
    Invalid,
    /// Apache Groovy may accept the program, but this implementation lacks
    /// the named feature.
    Unsupported {
        /// What is missing, for example "`@CompileStatic`".
        feature: String,
    },
    /// The program threw an exception that it did not catch.
    Exception {
        /// Fully qualified Java class name.
        class: String,
        /// The exception's message, if it has one.
        message: Option<String>,
    },
}

/// A problem at a place in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    kind: Kind,
    message: String,
    span: Span,
    help: Option<String>,
}

impl Diagnostic {
    /// The program is not valid Groovy.
    pub fn invalid(message: impl Into<String>, span: Span) -> Self {
        Self {
            kind: Kind::Invalid,
            message: message.into(),
            span,
            help: None,
        }
    }

    /// The program uses `feature`, which is not implemented.
    pub fn unsupported(feature: impl Into<String>, span: Span) -> Self {
        let feature = feature.into();
        Self {
            message: format!("not supported yet: {feature}"),
            kind: Kind::Unsupported { feature },
            span,
            help: None,
        }
    }

    /// The program threw an exception.
    pub fn exception(class: impl Into<String>, message: Option<String>, span: Span) -> Self {
        let class = class.into();
        Self {
            message: match &message {
                Some(message) => format!("{class}: {message}"),
                None => class.clone(),
            },
            kind: Kind::Exception { class, message },
            span,
            help: None,
        }
    }

    /// Adds advice on how to continue.
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Why the program was rejected or stopped.
    pub fn kind(&self) -> &Kind {
        &self.kind
    }

    /// The place the problem is at.
    pub fn span(&self) -> Span {
        self.span
    }

    /// How a run stopped by this diagnostic ends.
    pub fn ending(&self, source: &SourceFile) -> Ending {
        match &self.kind {
            Kind::Invalid => Ending::CompileError {
                line: Some(source.position(self.span.start).line),
            },
            Kind::Unsupported { feature } => Ending::Unsupported {
                feature: feature.clone(),
            },
            Kind::Exception { class, message } => Ending::Exception {
                class: class.clone(),
                message: message.clone(),
            },
        }
    }

    /// Formats the diagnostic with the source lines it refers to.
    pub fn render(&self, source: &SourceFile, color: bool) -> String {
        let renderer = if color {
            Renderer::styled()
        } else {
            Renderer::plain()
        };
        let snippet = Snippet::source(source.text())
            .path(source.name())
            .annotation(AnnotationKind::Primary.span(self.span.into()));
        let mut group = Level::ERROR
            .primary_title(self.message.as_str())
            .element(snippet);
        if let Some(help) = &self.help {
            group = group.element(Level::HELP.message(help.as_str()));
        }
        renderer.render(&[group]).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_location_and_help() {
        let source = SourceFile::new("a.groovy", "def x = 1\n@Grab('a:b:1') def y\n").unwrap();
        let text = Diagnostic::unsupported("`@Grab`", Span::new(10, 15))
            .with_help("remove the annotation")
            .render(&source, false);
        assert!(text.contains("error: not supported yet: `@Grab`"), "{text}");
        assert!(text.contains("a.groovy:2:1"), "{text}");
        assert!(text.contains("^^^^^"), "{text}");
        assert!(text.contains("help: remove the annotation"), "{text}");
    }

    #[test]
    fn renders_at_the_end_of_empty_source() {
        let source = SourceFile::new("a.groovy", "").unwrap();
        let text = Diagnostic::invalid("unexpected end", Span::new(0, 0)).render(&source, false);
        assert!(text.contains("unexpected end"), "{text}");
    }

    #[test]
    fn ending_depends_on_kind() {
        let source = SourceFile::new("a.groovy", "a\nb").unwrap();
        let span = Span::new(2, 3);
        assert_eq!(
            Diagnostic::invalid("bad", span).ending(&source),
            Ending::CompileError { line: Some(2) }
        );
        assert_eq!(
            Diagnostic::unsupported("x", span)
                .ending(&source)
                .exit_code(),
            3
        );
    }
}
