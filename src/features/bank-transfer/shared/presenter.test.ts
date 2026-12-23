import { describe, expect, it } from "vitest";
import { paymentMethodKey } from "./presenter";

describe("paymentMethodKey (#642)", () => {
  it("names each direct payment method, and no wire", () => {
    expect(paymentMethodKey("PATIENT_CHECK")).toBe("transfer.type_check");
    expect(paymentMethodKey("PATIENT_CREDIT_CARD")).toBe("transfer.type_credit_card");
    expect(paymentMethodKey("PATIENT_CASH")).toBe("transfer.type_cash");
    expect(paymentMethodKey("FUND_WIRE")).toBeNull();
  });
});
