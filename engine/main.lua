-- La Flam charge ce fichier puis appelle setup(). Aucun require avant : il échouerait.
function setup()
    Global = require("global")
    Global.init()
    Global.setBackToLibrary()
    Global.load_module("reader", "1_0_0").create({})
end
