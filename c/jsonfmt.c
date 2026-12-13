#include "jsonfmt.h"

#include <ctype.h>
#include <stdio.h>
#include <string.h>

#define MAX_JSON_DEPTH 128U
#define MAX_JSON_OUTPUT (64U * 1024U * 1024U)

struct parser {
    const char *text;
    size_t length;
    size_t position;
};

static void skip_space(struct parser *parser) {
    while (parser->position < parser->length &&
           (parser->text[parser->position] == ' ' || parser->text[parser->position] == '\t' ||
            parser->text[parser->position] == '\r' || parser->text[parser->position] == '\n'))
        ++parser->position;
}

static int parse_value(struct parser *parser, unsigned depth);

static int parse_string(struct parser *parser) {
    if (parser->position >= parser->length || parser->text[parser->position++] != '"') return -1;
    while (parser->position < parser->length) {
        unsigned char byte = (unsigned char)parser->text[parser->position++];
        if (byte == '"') return 0;
        if (byte < 0x20) return -1;
        if (byte == '\\') {
            size_t index;
            if (parser->position >= parser->length) return -1;
            byte = (unsigned char)parser->text[parser->position++];
            if (strchr("\"\\/bfnrt", byte)) continue;
            if (byte != 'u' || parser->length - parser->position < 4U) return -1;
            for (index = 0; index < 4U; ++index)
                if (!isxdigit((unsigned char)parser->text[parser->position++])) return -1;
        }
    }
    return -1;
}

static int parse_number(struct parser *parser) {
    size_t start = parser->position;
    if (parser->position < parser->length && parser->text[parser->position] == '-') ++parser->position;
    if (parser->position >= parser->length) return -1;
    if (parser->text[parser->position] == '0') ++parser->position;
    else if (parser->text[parser->position] >= '1' && parser->text[parser->position] <= '9')
        while (parser->position < parser->length && isdigit((unsigned char)parser->text[parser->position]))
            ++parser->position;
    else return -1;
    if (parser->position < parser->length && parser->text[parser->position] == '.') {
        ++parser->position;
        if (parser->position >= parser->length || !isdigit((unsigned char)parser->text[parser->position])) return -1;
        while (parser->position < parser->length && isdigit((unsigned char)parser->text[parser->position]))
            ++parser->position;
    }
    if (parser->position < parser->length &&
        (parser->text[parser->position] == 'e' || parser->text[parser->position] == 'E')) {
        ++parser->position;
        if (parser->position < parser->length &&
            (parser->text[parser->position] == '+' || parser->text[parser->position] == '-'))
            ++parser->position;
        if (parser->position >= parser->length || !isdigit((unsigned char)parser->text[parser->position])) return -1;
        while (parser->position < parser->length && isdigit((unsigned char)parser->text[parser->position]))
            ++parser->position;
    }
    return parser->position > start ? 0 : -1;
}

static int parse_compound(struct parser *parser, unsigned depth, char closing, int object) {
    if (depth >= MAX_JSON_DEPTH) return -2;
    ++parser->position;
    skip_space(parser);
    if (parser->position < parser->length && parser->text[parser->position] == closing) {
        ++parser->position;
        return 0;
    }
    for (;;) {
        int result;
        if (object) {
            if (parse_string(parser) != 0) return -1;
            skip_space(parser);
            if (parser->position >= parser->length || parser->text[parser->position++] != ':') return -1;
            skip_space(parser);
        }
        result = parse_value(parser, depth + 1U);
        if (result != 0) return result;
        skip_space(parser);
        if (parser->position >= parser->length) return -1;
        if (parser->text[parser->position] == closing) {
            ++parser->position;
            return 0;
        }
        if (parser->text[parser->position++] != ',') return -1;
        skip_space(parser);
    }
}

static int parse_value(struct parser *parser, unsigned depth) {
    const char *remaining;
    size_t available;
    skip_space(parser);
    if (parser->position >= parser->length) return -1;
    remaining = parser->text + parser->position;
    available = parser->length - parser->position;
    switch (*remaining) {
        case '"': return parse_string(parser);
        case '{': return parse_compound(parser, depth, '}', 1);
        case '[': return parse_compound(parser, depth, ']', 0);
        case 't': if (available >= 4U && !memcmp(remaining, "true", 4U)) { parser->position += 4U; return 0; } break;
        case 'f': if (available >= 5U && !memcmp(remaining, "false", 5U)) { parser->position += 5U; return 0; } break;
        case 'n': if (available >= 4U && !memcmp(remaining, "null", 4U)) { parser->position += 4U; return 0; } break;
        default: return parse_number(parser);
    }
    return -1;
}

/* Offset of the first byte of an invalid UTF-8 sequence, or length when the
   whole text is valid (RFC 3629: no overlongs, surrogates or > U+10FFFF). */
static size_t utf8_invalid_at(const unsigned char *text, size_t length) {
    size_t index = 0;
    while (index < length) {
        unsigned char lead = text[index];
        size_t extra, offset;
        unsigned char low = 0x80U, high = 0xbfU;
        if (lead < 0x80U) { ++index; continue; }
        if (lead >= 0xc2U && lead <= 0xdfU) extra = 1;
        else if (lead >= 0xe0U && lead <= 0xefU) {
            extra = 2;
            if (lead == 0xe0U) low = 0xa0U;
            else if (lead == 0xedU) high = 0x9fU;
        } else if (lead >= 0xf0U && lead <= 0xf4U) {
            extra = 3;
            if (lead == 0xf0U) low = 0x90U;
            else if (lead == 0xf4U) high = 0x8fU;
        } else return index;
        if (length - index <= extra) return index;
        for (offset = 1; offset <= extra; ++offset) {
            unsigned char byte = text[index + offset];
            if (offset == 1 ? (byte < low || byte > high) : (byte < 0x80U || byte > 0xbfU)) return index;
        }
        index += extra + 1U;
    }
    return length;
}

static int validate_json(const char *text, size_t length) {
    struct parser parser = {text, length, 0};
    int result = parse_value(&parser, 0);
    size_t invalid;
    skip_space(&parser);
    if (result == -2) fputs("json: nesting limit exceeded\n", stderr);
    else if (result != 0 || parser.position != length)
        fprintf(stderr, "json: invalid syntax near byte %zu\n", parser.position);
    if (result != 0 || parser.position != length) return -1;
    invalid = utf8_invalid_at((const unsigned char *)text, length);
    if (invalid != length) {
        fprintf(stderr, "json: invalid UTF-8 near byte %zu\n", invalid);
        return -1;
    }
    return 0;
}

static int emit_character(FILE *output, int character, size_t *count) {
    if (*count == MAX_JSON_OUTPUT) return -1;
    ++*count;
    return output && fputc(character, output) == EOF ? -2 : 0;
}

static int emit_text(FILE *output, const char *text, size_t *count) {
    for (; *text; ++text) {
        int result = emit_character(output, (unsigned char)*text, count);
        if (result != 0) return result;
    }
    return 0;
}

static int emit_indent(FILE *output, unsigned depth, size_t *count) {
    unsigned index;
    for (index = 0; index < depth * 2U; ++index) {
        int result = emit_character(output, ' ', count);
        if (result != 0) return result;
    }
    return 0;
}

/* Copy one byte of a string literal. DEL and the C1 controls U+0080..U+009F
   (UTF-8 C2 80..C2 9F) act on terminals, so they are written as the
   equivalent \u00XX escapes; the JSON value is unchanged. *consumed is set to
   the number of input bytes used. */
static int emit_string_byte(const char *text, size_t length, size_t index, FILE *output,
                            size_t *count, size_t *consumed) {
    static const char hex[] = "0123456789abcdef";
    unsigned char byte = (unsigned char)text[index];
    *consumed = 1;
    if (byte == 0x7fU) return emit_text(output, "\\u007f", count);
    if (byte == 0xc2U && index + 1U < length) {
        unsigned char next = (unsigned char)text[index + 1U];
        if (next >= 0x80U && next <= 0x9fU) {
            char escape[7] = {'\\', 'u', '0', '0', hex[next >> 4], hex[next & 0x0fU], '\0'};
            *consumed = 2;
            return emit_text(output, escape, count);
        }
    }
    return emit_character(output, byte, count);
}

/* Re-emit validated JSON, verbatim outside strings (compact) or re-indented
   with two spaces per level (pretty). */
static int format_json(const char *text, size_t length, int pretty, FILE *output, size_t *count) {
    size_t index = 0;
    unsigned depth = 0;
    int in_string = 0;
    int escaped = 0;

    while (index < length) {
        unsigned char byte = (unsigned char)text[index];
        int result;
        if (in_string) {
            size_t consumed;
            if (escaped) escaped = 0;
            else if (byte == '\\') escaped = 1;
            else if (byte == '"') in_string = 0;
            result = emit_string_byte(text, length, index, output, count, &consumed);
            if (result) return result;
            index += consumed;
            continue;
        }
        ++index;
        if (byte == '"') {
            in_string = 1;
            if ((result = emit_character(output, byte, count)) != 0) return result;
        } else if (!pretty) {
            if ((result = emit_character(output, byte, count)) != 0) return result;
        } else if (byte == '{' || byte == '[') {
            size_t next = index;
            char closing = byte == '{' ? '}' : ']';
            if ((result = emit_character(output, byte, count)) != 0) return result;
            ++depth;
            while (next < length && isspace((unsigned char)text[next])) ++next;
            if (next < length && text[next] != closing) {
                if ((result = emit_character(output, '\n', count)) != 0 ||
                    (result = emit_indent(output, depth, count)) != 0) return result;
            }
        } else if (byte == '}' || byte == ']') {
            size_t previous = index - 1U;
            char opening = byte == '}' ? '{' : '[';
            while (previous > 0 && isspace((unsigned char)text[previous - 1U])) --previous;
            --depth;
            if (previous > 0 && text[previous - 1U] != opening) {
                if ((result = emit_character(output, '\n', count)) != 0 ||
                    (result = emit_indent(output, depth, count)) != 0) return result;
            }
            if ((result = emit_character(output, byte, count)) != 0) return result;
        } else if (byte == ',') {
            if ((result = emit_character(output, ',', count)) != 0 ||
                (result = emit_character(output, '\n', count)) != 0 ||
                (result = emit_indent(output, depth, count)) != 0) return result;
        } else if (byte == ':') {
            if ((result = emit_character(output, ':', count)) != 0 ||
                (result = emit_character(output, ' ', count)) != 0) return result;
        } else if (!isspace(byte)) {
            if ((result = emit_character(output, byte, count)) != 0) return result;
        }
    }
    return emit_character(output, '\n', count);
}

int print_json(const char *text, size_t length, int pretty) {
    size_t output_size = 0;
    int result;
    if (!text || validate_json(text, length) != 0) return -1;
    result = format_json(text, length, pretty, NULL, &output_size);
    if (result == -1) {
        fprintf(stderr, "json: formatted output exceeds %u-byte limit\n", MAX_JSON_OUTPUT);
        return -1;
    }
    output_size = 0;
    if (format_json(text, length, pretty, stdout, &output_size) != 0 || fflush(stdout) != 0) {
        perror("json: stdout");
        return -1;
    }
    return 0;
}
