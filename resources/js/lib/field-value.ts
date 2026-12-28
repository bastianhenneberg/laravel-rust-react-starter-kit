/**
 * A value as a one-line field holds it: an input drops line breaks, and an email input also the spaces around the
 * address. Compared as it is stored, a value holding them would look changed though nobody touched the field.
 */
export const oneLine = (value: string) => value.replace(/[\r\n]/g, '');

export const oneAddress = (value: string) => oneLine(value).trim();

/** A value as a text area holds it, which makes every line break the same one. */
export const lines = (value: string) => value.replace(/\r\n?/g, '\n');
