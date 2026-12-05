// Material's colour utilities import their own files without ".js", which Node does not
// accept: this puts it back. Used by make-theme.mjs only.
export async function resolve(specifier, context, next) {
  try {
    return await next(specifier, context);
  } catch (error) {
    if (error.code === "ERR_MODULE_NOT_FOUND" && specifier.startsWith(".")) return next(`${specifier}.js`, context);
    throw error;
  }
}
