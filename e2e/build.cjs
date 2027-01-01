"use strict";
const { execFileSync } = require("node:child_process");
module.exports = async function buildPractice() {
  execFileSync("cargo", ["build", "--locked", "--bin", "enamel"], { stdio: "inherit" });
};
