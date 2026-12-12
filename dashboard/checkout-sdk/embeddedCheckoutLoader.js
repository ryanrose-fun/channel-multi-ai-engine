var __rest = (this && this.__rest) || function (s, e) {
    var t = {};
    for (var p in s) if (Object.prototype.hasOwnProperty.call(s, p) && e.indexOf(p) < 0)
        t[p] = s[p];
    if (s != null && typeof Object.getOwnPropertySymbols === "function")
        for (var i = 0, p = Object.getOwnPropertySymbols(s); i < p.length; i++) {
            if (e.indexOf(p[i]) < 0 && Object.prototype.propertyIsEnumerable.call(s, p[i]))
                t[p[i]] = s[p[i]];
        }
    return t;
};
import { MODE } from './constants.js';
import { RevolutPaymentsVersionLoader } from './versionLoader.js';
import { loadRevolutCheckout } from './loader.js';
var loadedEmbeddedCheckoutInstance = null;
export function RevolutEmbeddedCheckoutLoader(_a) {
    var _b = _a.mode, mode = _b === void 0 ? RevolutEmbeddedCheckoutLoader.mode : _b, props = __rest(_a, ["mode"]);
    if (loadedEmbeddedCheckoutInstance) {
        var instance = loadedEmbeddedCheckoutInstance(props);
        return Promise.resolve(instance);
    }
    return RevolutPaymentsVersionLoader(mode)
        .then(function (version) { return loadRevolutCheckout(version, mode, 'EmbeddedCheckout'); })
        .then(function (revolutCheckout) {
        loadedEmbeddedCheckoutInstance = revolutCheckout.embeddedCheckout;
        return revolutCheckout.embeddedCheckout(props);
    });
}
RevolutEmbeddedCheckoutLoader.mode = MODE.PRODUCTION;
