import type {
  DeleteSecret,
  EffectHandler,
  FetchSecret,
  Location,
  SecretDeleteResponse,
  SecretFetchResponse,
  SecretStoreResponse,
  StoreSecret,
} from "shared_types/app";
import type { HttpRequest, HttpResult } from "shared_types/crux_http";
import type { GetValue, SetValue, ValueResult } from "shared_types/crux_kv";
import type { ClearTimer, NotifyAfter, TimerId } from "shared_types/crux_time";

import * as http from "./http";
import * as kv from "./kv";
import * as location from "./location";
import * as secret from "./secret";
import * as time from "./time";

/// The shell's side of the effect protocol.
///
/// `WeatherHandler` implements the generated `EffectHandler`: one method per
/// operation the app declares, each returning the single output that operation
/// is answered with. The generated `EffectDispatcher` does the resolving, so
/// nothing here decides when — or how often — to call `resolve`.
///
/// There is no `render` method: the generated `Core` intercepts `Render`
/// before the dispatcher sees it and calls the `onView` callback instead.
export class WeatherHandler implements EffectHandler {
  // ANCHOR: http
  http(operation: HttpRequest): Promise<HttpResult> {
    return http.request(operation);
  }
  // ANCHOR_END: http

  kvGet(operation: GetValue): Promise<ValueResult> {
    return kv.get(operation);
  }

  kvSet(operation: SetValue): Promise<ValueResult> {
    return kv.set(operation);
  }

  timeNotifyAfter(operation: NotifyAfter): Promise<TimerId> {
    return time.notifyAfter(operation);
  }

  timeClear(operation: ClearTimer): Promise<TimerId> {
    return time.clear(operation);
  }

  isLocationEnabled(): Promise<boolean> {
    return location.isLocationEnabled();
  }

  getLocation(): Promise<Location | null> {
    return location.getLocation();
  }

  fetchSecret(operation: FetchSecret): Promise<SecretFetchResponse> {
    return secret.fetch(operation);
  }

  storeSecret(operation: StoreSecret): Promise<SecretStoreResponse> {
    return secret.store(operation);
  }

  deleteSecret(operation: DeleteSecret): Promise<SecretDeleteResponse> {
    return secret.remove(operation);
  }
}
